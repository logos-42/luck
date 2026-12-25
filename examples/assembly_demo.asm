# assembly_demo.asm — hand-written Luckin stack assembly
# Demonstrates: field/region declarations, a loop, a function, flatten, print.
FIELD flow 1 0 0
REGION A 0 1
MU m 0
KAPPA 1

# loop counter: repeat flatten A twice (second pass costs 0)
PUSH 2
STORE_GLOBAL counter
LABEL loop
FLATTEN A
LOAD_GLOBAL counter
PUSH 1
SUB
STORE_GLOBAL counter
LOAD_GLOBAL counter
JNZ loop

# assertions: Q_A == 0 and field == [1/2, 1/2, 0]
PUSH_ENERGY A
PUSH 0
EQ
ASSERT_TRUE
ASSERT_FIELD flow EQ 1/2 1/2 0

# exact built-in stack ops: abs, min, max
PUSH -3/2
ABS
PUSH 3/2
EQ
ASSERT_TRUE
PUSH 4
PUSH 2
MIN
PUSH 2
EQ
ASSERT_TRUE
PUSH -1
PUSH 2
MAX
PUSH 2
EQ
ASSERT_TRUE

# phase-vibration prediction formulas
PUSH 1/2
CLOSURE
PUSH -1
EQ
ASSERT_TRUE
PUSH 1
SPINOR_SIGN
PUSH -1
EQ
ASSERT_TRUE
PUSH 1
THRESHOLD
PUSH 3/4
EQ
ASSERT_TRUE
PUSH 0
PUSH 1
PASS3
PUSH 0
EQ
ASSERT_TRUE
PUSH_RCI m
PUSH 0
EQ
ASSERT_TRUE
PUSH 1
PUSH 2
PUSH 2
PROPER_TIME
PUSH 0
EQ
ASSERT_TRUE
PUSH 10
PUSH 3
PUSH 2
PUSH 10
HOLO_OK
PUSH 1
EQ
ASSERT_TRUE

# complex numbers, determinants and geometry ops
PUSH -1
SQRT
PUSH 1i
EQ
ASSERT_TRUE
PUSH 1
PUSH 2
PUSH 3
PUSH 4
CROSS2
PUSH -2
EQ
ASSERT_TRUE
PUSH 1
PUSH 2
PUSH 3
PUSH 4
PUSH 5
PUSH 6
CROSS_X
PUSH -3
EQ
ASSERT_TRUE
PUSH 1
PUSH 2
PUSH 3
PUSH 4
PUSH 2
DET_N
PUSH -2
EQ
ASSERT_TRUE
PUSH 1
PUSH 2
PUSH 3
PUSH 4
PUSH 2
DOT_N
PUSH 11
EQ
ASSERT_TRUE

# function double(x) = x * 2
PUSH 5
CALL double 1
PRINT_NAMED "double(5)"

PRINT_FIELD flow
PUSH_COST
PRINT_NAMED "cost"
PUSH_STEPS
PRINT_NAMED "steps"
HALT

# function definitions live after HALT
FUNC double x
LABEL fn_double
LOAD_LOCAL x
PUSH 2
MUL
RET
