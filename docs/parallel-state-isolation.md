# luckc callback-thread state isolation design (prerequisite for parallel function codegen)

Goal: let the Luck runtime run the "compile one function body" Luck callback on worker
threads and still produce output byte-identical to sequential compilation. Today only
safe parallel prefetch is implemented (tokenize_all chunked lexing + fn_cache_blocks
parallel cache reads) plus function-boundary content-addressed caching. True parallel
codegen requires the state isolation below.

## 1. luckc global state classification

Read-only shared (worker threads only read; spawn with Rc snapshot):
- TOKS, KINDS, BRACE_END: token texts / kinds / brace-pair boundary tables.
- PREC_K, OPK, SUFK: precedence/opcode/suffix boundary tables (constants).
- FUNCS, FN_NAMES, FN_PARAMS, FN_BODY_START, FN_BODY_END: set once by pre_scan.

Per-task mutable (must be thread-private, never shared):
- POS (parse cursor), LABELS, IN_FN, LOCALS, CUR_FN.
- OUTLINES (output line buffer), LOOP_BR, LOOP_CO (break/continue label stacks).
- `_cN` temporaries are function-local in Luck and already isolated.

## 2. Pure task interface on the luckc side

Extract the gen_functions loop body into a function depending only on
(shared read-only tables, function index k):

    compile_fn_block(k, shared) -> Block { lines: [str], labels_used: int }

- shared: TOKS/KINDS/BRACE_END/PREC_K/OPK/SUFK + FN_* metadata (read-only).
- init per task: POS = FN_BODY_START[k]+1, LABELS = 0, CUR_FN = FN_NAMES[k],
  IN_FN = 1, LOCALS = copy(params), OUTLINES = [], LOOP_BR/LOOP_CO = [].
- Labels are namespaced `prefix_<fn>_<n>` and LABELS restarts at 0 per function,
  so block text depends only on k's token span and signature, not on order.
- Cache key = fnv1(token span + signature) via fn_span_key.

## 3. Minimal callback-thread runtime primitive (design)

New builtin `parallel_call(fn_name, items) -> [results]` (same semantics in VM and native):
- Snapshot current globals read-only (Rc shares); each worker gets its own mutable
  globals map copy (copy-on-write on first store).
- Spawn one std::thread per item, call the Luck function on that private state.
- Collect results in item order; callbacks may only write task-private results, never
  shared globals. Main thread merges in order.
- Callback must be reentrant (no dependence on other tasks' side effects);
  compile_fn_block satisfies this (read-only shared + returns Block).

## 4. gen_functions parallel flow (Phase 2)

1. Main thread: tokenize_all + pre_scan -> read-only tables.
2. fn_cache_blocks parallel cache lookup; M = miss function indices.
3. If runtime has parallel_call:
   `blocks = parallel_call("compile_fn_block", M)` (per-task POS/LABELS/OUTLINES);
   otherwise compile sequentially (current byte-identical path).
4. Main thread concatenates blocks for k=0..N into OUTLINES; cache writes use
   tmp+rename atomically to avoid concurrent same-key writes.
5. Invariant: sequential and parallel outputs must be byte-identical (`cmp`);
   self-host fixpoint must stay byte-identical.

## 5. Current status

- Done: function-boundary cache (fn_cache_blocks/fn_cache_save), label namespace +
  per-function LABELS reset, parallel prefetch reads, tokenize_all chunked threads.
- Done: typedgen runtime `parallel_call` via Arc/OnceLock (Sd/arrays Send+Sync), State
  Clone per worker, `par_map_state` scoped threads; luckc `gen_one_fn(k)` task
  function + parallel path (gated `LUCK_PARALLEL=1`); VM side keeps sequential
  `parallel_available()=0`. Output byte-identical to sequential; on the shared
  test server (load ~6.5) parallel version measured slower than sequential
  (thread/allocator contention), so it remains opt-in pending tuning.
- Risk: gen_stmt/gen_expr deeply depend on global POS/LOCALS/LOOP_*; mechanical
  refactor to a thread-local State object is recommended before enabling threads.
