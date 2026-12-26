use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::ast::*;
use crate::LangError;

/// 对照 Rust 模块系统实现的 Luck 模块展开与解析。
///
/// 支持嵌套模块、`pub` 可见性、`use`/`use ... as ...`/嵌套分组 `use`/
/// 通配 `use module.*`、`pub use` 重导出、`self`/`super` 相对路径与 `crate` 根路径，以及模块内的
/// `fn`/`let`/`phase`/`mu`/`field`/`region`/`snapshot` 声明。
/// 展开结果把所有合格名称改写为以点分隔的全局名称，供分析器与
/// Luck-ASM 编译器共用。

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ItemKind {
    Function,
    Let,
    Phase,
    Mu,
    Field,
    Region,
    Snapshot,
}

impl ItemKind {
    fn describe(self) -> &'static str {
        match self {
            ItemKind::Function => "function",
            ItemKind::Let => "variable",
            ItemKind::Phase => "phase",
            ItemKind::Mu => "mu state",
            ItemKind::Field => "field",
            ItemKind::Region => "region",
            ItemKind::Snapshot => "snapshot",
        }
    }
}

#[derive(Clone, Debug)]
struct ItemInfo {
    owner: String,
    public: bool,
    kind: ItemKind,
}

#[derive(Clone, Debug)]
struct Alias {
    target: Vec<String>,
    public: bool,
    line: usize,
}

#[derive(Clone, Debug)]
enum Resolved {
    Module(String),
    Item {
        name: String,
        owner: String,
        kind: ItemKind,
    },
}

struct PendingUse {
    module: String,
    item: UseItem,
    public: bool,
    line: usize,
}

/// `use` 路径解析结果：可以是模块本身（用于通配导入或模块别名），
/// 也可以是已解析到全限定名的具体成员。
#[derive(Clone, Debug)]
enum UseTarget {
    Module(Vec<String>),
    Item(Vec<String>),
}

#[derive(Default)]
struct World {
    modules: BTreeSet<String>,
    module_parent: BTreeMap<String, String>,
    module_public: BTreeMap<String, bool>,
    items: BTreeMap<String, ItemInfo>,
    aliases: BTreeMap<String, BTreeMap<String, Alias>>,
    local_names: BTreeMap<String, BTreeSet<String>>,
}

pub fn expand_modules(program: &[Stmt]) -> Result<Vec<Stmt>, LangError> {
    let mut world = World::default();
    world.modules.insert(String::new());
    world.local_names.insert(String::new(), BTreeSet::new());
    let mut pending_uses = Vec::new();
    collect_block(program, "", &mut world, &mut pending_uses)?;
    resolve_uses(&mut world, pending_uses)?;

    let mut out = Vec::new();
    flatten_stmts(program, "", &world, &mut out)?;
    Ok(out)
}

fn qualify(prefix: &str, name: &str) -> String {
    if prefix.is_empty() {
        name.to_string()
    } else {
        format!("{prefix}.{name}")
    }
}

fn split_name(name: &str) -> Vec<String> {
    name.split('.').map(|s| s.to_string()).collect()
}

fn module_parent(module: &str) -> Result<String, LangError> {
    if module.is_empty() {
        return Err(LangError::new("cannot use `super` above the crate root"));
    }
    Ok(match module.rsplit_once('.') {
        Some((parent, _)) => parent.to_string(),
        None => String::new(),
    })
}

/// 判断访问位置是否位于 `owner` 模块（或其子模块）内部。
/// 根模块拥有所有后代，因此空 owner 对所有模块可见。
fn is_inside(access: &str, owner: &str) -> bool {
    owner.is_empty() || access == owner || access.starts_with(&format!("{owner}."))
}

fn can_access_module(world: &World, module: &str, access: &str) -> bool {
    if module.is_empty() {
        return true;
    }
    let public = *world.module_public.get(module).unwrap_or(&false);
    if public {
        return true;
    }
    let parent = world.module_parent.get(module).map(String::as_str).unwrap_or("");
    is_inside(access, parent)
}

fn can_access_item(item: &ItemInfo, access: &str) -> bool {
    item.public || is_inside(access, &item.owner)
}

fn reserve_local_name(world: &mut World, module: &str, name: &str, line: usize, what: &str) -> Result<(), LangError> {
    let set = world.local_names.entry(module.to_string()).or_default();
    if !set.insert(name.to_string()) {
        return Err(LangError::at(
            line,
            format!("module {} already defines a member or import named {name:?} (while adding {what})", display_module(module)),
        ));
    }
    Ok(())
}

fn display_module(module: &str) -> &str {
    if module.is_empty() { "<root>" } else { module }
}

fn add_item(
    world: &mut World,
    module: &str,
    name: &str,
    public: bool,
    kind: ItemKind,
    line: usize,
) -> Result<(), LangError> {
    reserve_local_name(world, module, name, line, kind.describe())?;
    let full = qualify(module, name);
    world.items.insert(
        full,
        ItemInfo {
            owner: module.to_string(),
            public,
            kind,
        },
    );
    Ok(())
}

fn unwrap_export(st: &Stmt) -> (&Stmt, bool) {
    match st {
        Stmt::Export { inner, .. } => (inner.as_ref(), true),
        other => (other, false),
    }
}

fn collect_block(
    stmts: &[Stmt],
    module: &str,
    world: &mut World,
    pending_uses: &mut Vec<PendingUse>,
) -> Result<(), LangError> {
    for original in stmts {
        let (st, public) = unwrap_export(original);
        let line = original.line();
        match st {
            Stmt::Module { name, body, line } => {
                let full = qualify(module, name);
                if world.modules.contains(&full) {
                    return Err(LangError::at(*line, format!("duplicate module {full:?}")));
                }
                // 模块名与同层普通成员共享命名空间，避免 `m.x` 产生歧义。
                reserve_local_name(world, module, name, *line, "module")?;
                world.modules.insert(full.clone());
                world.module_parent.insert(full.clone(), module.to_string());
                world.module_public.insert(
                    full.clone(),
                    public || module.is_empty(),
                );
                world.local_names.entry(full.clone()).or_default();
                collect_block(body, &full, world, pending_uses)?;
            }
            Stmt::Use { items, line } => {
                for item in items {
                    if item.path.is_empty() {
                        return Err(LangError::at(*line, "use path cannot be empty"));
                    }
                    pending_uses.push(PendingUse {
                        module: module.to_string(),
                        item: item.clone(),
                        public,
                        line: *line,
                    });
                }
            }
            Stmt::FnDef(f) => {
                add_item(world, module, &f.name, public, ItemKind::Function, f.line)?;
            }
            Stmt::Let { name, line, .. } => {
                add_item(world, module, name, public, ItemKind::Let, *line)?;
            }
            Stmt::PhaseDecl { name, line, .. } => {
                add_item(world, module, name, public, ItemKind::Phase, *line)?;
            }
            Stmt::MuDecl { name, line, .. } => {
                add_item(world, module, name, public, ItemKind::Mu, *line)?;
            }
            Stmt::FieldDecl { name, line, .. } => {
                add_item(world, module, name, public, ItemKind::Field, *line)?;
            }
            Stmt::RegionDecl { name, line, .. } => {
                add_item(world, module, name, public, ItemKind::Region, *line)?;
            }
            Stmt::SnapshotDecl { name, line, .. } => {
                add_item(world, module, name, public, ItemKind::Snapshot, *line)?;
            }
            Stmt::ParamDecl { name, line, .. } => {
                if !module.is_empty() {
                    return Err(LangError::at(
                        *line,
                        "modules may only contain fn, let, phase, mu, field, region, snapshot, nested module, and use declarations",
                    ));
                }
                reserve_local_name(world, module, name, *line, "parameter")?;
            }
            Stmt::Import { path, line } => {
                return Err(LangError::at(*line, format!("unresolved import {path:?}")));
            }
            _ if !module.is_empty() => {
                return Err(LangError::at(
                    line,
                    "modules may only contain fn, let, phase, mu, field, region, snapshot, nested module, and use declarations",
                ));
            }
            _ => {}
        }
    }
    Ok(())
}

fn try_resolve_use(
    world: &World,
    pending: &PendingUse,
) -> Result<Option<UseTarget>, LangError> {
    let path = &pending.item.path;
    if path.is_empty() {
        return Err(LangError::at(pending.line, "use path cannot be empty"));
    }
    // `use a.b.self` / `use a.{self}` 表示导入模块 a.b 本身；
    // 递归解析前缀并要求它确实是模块。
    if path.len() > 1 && path.last().map(String::as_str) == Some("self") {
        let prefix = &path[..path.len() - 1];
        return match try_resolve_use_path(world, prefix, &pending.module, pending.line)? {
            None => Ok(None),
            Some(UseTarget::Module(segs)) => Ok(Some(UseTarget::Module(segs))),
            Some(UseTarget::Item(segs)) => Err(LangError::at(
                pending.line,
                format!(
                    "use path {}.self requires a module prefix, but {:?} is an item",
                    prefix.join("."),
                    segs.join(".")
                ),
            )),
        };
    }
    try_resolve_use_path(world, path, &pending.module, pending.line)
}

fn try_resolve_use_path(
    world: &World,
    path: &[String],
    module: &str,
    line: usize,
) -> Result<Option<UseTarget>, LangError> {
    if path.is_empty() {
        return Err(LangError::at(line, "use path cannot be empty"));
    }
    let mut segs = path.to_vec();
    let mut relative = module.to_string();
    let mut anchored = false;
    if segs.first().map(String::as_str) == Some("crate") {
        segs.remove(0);
        relative.clear();
        anchored = true;
        if segs.is_empty() {
            return Ok(Some(UseTarget::Module(Vec::new())));
        }
    } else if segs.first().map(String::as_str) == Some("self") {
        segs.remove(0);
        anchored = true;
        if segs.is_empty() {
            let target = if relative.is_empty() { Vec::new() } else { split_name(&relative) };
            return Ok(Some(UseTarget::Module(target)));
        }
    } else if segs.first().map(String::as_str) == Some("super") {
        while segs.first().map(String::as_str) == Some("super") {
            relative = module_parent(&relative)?;
            segs.remove(0);
        }
        anchored = true;
        if segs.is_empty() {
            let target = if relative.is_empty() { Vec::new() } else { split_name(&relative) };
            return Ok(Some(UseTarget::Module(target)));
        }
    }

    let resolved = if anchored || relative.is_empty() {
        walk_relative(world, &relative, &segs, module)?
    } else {
        match walk_relative(world, &relative, &segs, module)? {
            Some(r) => Some(r),
            None => walk_relative(world, "", &segs, module)?,
        }
    };
    match resolved {
        None => Ok(None),
        Some(Resolved::Module(path)) => Ok(Some(UseTarget::Module(if path.is_empty() {
            Vec::new()
        } else {
            split_name(&path)
        }))),
        Some(Resolved::Item { name, .. }) => Ok(Some(UseTarget::Item(split_name(&name)))),
    }
}

fn natural_use_alias(item: &UseItem) -> String {
    if item.path.len() > 1 && item.path.last().map(String::as_str) == Some("self") {
        item.path[item.path.len() - 2].clone()
    } else {
        item.path.last().cloned().unwrap_or_default()
    }
}

fn add_glob_imports(
    world: &mut World,
    pending: &PendingUse,
    module_segs: &[String],
) -> Result<(), LangError> {
    let target_module = module_segs.join(".");
    if !world.modules.contains(&target_module) {
        return Err(LangError::at(
            pending.line,
            format!(
                "wildcard use {:?} does not name a module",
                pending.item.path.join(".")
            ),
        ));
    }
    let mut entries: Vec<(String, Vec<String>)> = Vec::new();
    for (full, item) in &world.items {
        if item.owner != target_module {
            continue;
        }
        let visible = can_access_item(item, &pending.module)
            && (!pending.public || item.public);
        if visible {
            if let Some(name) = full.rsplit('.').next() {
                entries.push((name.to_string(), split_name(full)));
            }
        }
    }
    for full in &world.modules {
        if full.is_empty() {
            continue;
        }
        if world.module_parent.get(full).map(String::as_str) != Some(target_module.as_str()) {
            continue;
        }
        let is_public = *world.module_public.get(full).unwrap_or(&false);
        let visible = can_access_module(world, full, &pending.module)
            && (!pending.public || is_public);
        if visible {
            if let Some(name) = full.rsplit('.').next() {
                entries.push((name.to_string(), split_name(full)));
            }
        }
    }
    if let Some(aliases) = world.aliases.get(&target_module) {
        for (name, alias) in aliases {
            let visible = (alias.public || is_inside(&pending.module, &target_module))
                && (!pending.public || alias.public);
            if visible {
                entries.push((name.clone(), alias.target.clone()));
            }
        }
    }
    entries.sort();
    for (name, target) in entries {
        reserve_local_name(world, &pending.module, &name, pending.line, "glob use import")?;
        world
            .aliases
            .entry(pending.module.clone())
            .or_default()
            .insert(
                name,
                Alias {
                    target,
                    public: pending.public,
                    line: pending.line,
                },
            );
    }
    Ok(())
}

fn resolve_uses(world: &mut World, mut pending: Vec<PendingUse>) -> Result<(), LangError> {
    while !pending.is_empty() {
        let mut next = Vec::new();
        let mut progressed = false;
        let mut first_error: Option<LangError> = None;
        for p in pending {
            match try_resolve_use(world, &p) {
                Ok(Some(target)) => {
                    if p.item.glob {
                        match target {
                            UseTarget::Module(module_segs) => {
                                add_glob_imports(world, &p, &module_segs)?;
                                progressed = true;
                            }
                            UseTarget::Item(segs) => {
                                return Err(LangError::at(
                                    p.line,
                                    format!(
                                        "wildcard use {:?} must refer to a module, but resolves to {:?}",
                                        p.item.path.join("."),
                                        segs.join(".")
                                    ),
                                ));
                            }
                        }
                        continue;
                    }
                    let alias_name = p
                        .item
                        .alias
                        .clone()
                        .unwrap_or_else(|| natural_use_alias(&p.item));
                    if alias_name.is_empty() {
                        return Err(LangError::at(p.line, "use alias cannot be empty"));
                    }
                    let target = match target {
                        UseTarget::Module(segs) | UseTarget::Item(segs) => segs,
                    };
                    let public = p.public;
                    reserve_local_name(world, &p.module, &alias_name, p.line, "use import")?;
                    world
                        .aliases
                        .entry(p.module.clone())
                        .or_default()
                        .insert(
                            alias_name,
                            Alias {
                                target,
                                public,
                                line: p.line,
                            },
                        );
                    progressed = true;
                }
                Ok(None) => next.push(p),
                Err(e) => {
                    if first_error.is_none() {
                        first_error = Some(e);
                    }
                    next.push(p);
                }
            }
        }
        if let Some(err) = first_error {
            // 如果本轮还有其他成功导入，允许未决条目再重试一轮以区分真实错误；
            // 若没有任何进展则直接报告首个错误。
            if !progressed {
                return Err(err);
            }
        }
        if !next.is_empty() && !progressed {
            let p = &next[0];
            return Err(LangError::at(
                p.line,
                format!(
                    "use path {:?} cannot be resolved in module {}",
                    p.item.path.join("."),
                    display_module(&p.module)
                ),
            ));
        }
        pending = next;
    }
    Ok(())
}

fn walk_relative(
    world: &World,
    start_module: &str,
    segs: &[String],
    access_from: &str,
) -> Result<Option<Resolved>, LangError> {
    if !world.modules.contains(start_module) {
        return Ok(None);
    }
    if segs.is_empty() {
        return Ok(Some(Resolved::Module(start_module.to_string())));
    }
    let mut cur = start_module.to_string();
    let mut queue: VecDeque<String> = segs.iter().cloned().collect();
    let mut guard = 0usize;
    while let Some(seg) = queue.pop_front() {
        guard += 1;
        if guard > 10_000 {
            return Err(LangError::new("module resolution exceeded alias expansion limit (cyclic use?)"));
        }
        let child = qualify(&cur, &seg);
        if world.modules.contains(&child) {
            if !can_access_module(world, &child, access_from) {
                return Err(LangError::new(format!(
                    "module {child:?} is private and cannot be accessed from {}",
                    display_module(access_from)
                )));
            }
            cur = child;
            if queue.is_empty() {
                return Ok(Some(Resolved::Module(cur)));
            }
            continue;
        }
        if let Some(alias) = world.aliases.get(&cur).and_then(|m| m.get(&seg)).cloned() {
            if !alias.public && !is_inside(access_from, &cur) {
                return Err(LangError::at(
                    alias.line,
                    format!("use alias {seg:?} in module {} is private", display_module(&cur)),
                ));
            }
            let mut expanded: VecDeque<String> = alias.target.into_iter().collect();
            expanded.extend(queue);
            queue = expanded;
            cur = String::new();
            if queue.is_empty() {
                return Ok(Some(Resolved::Module(String::new())));
            }
            continue;
        }
        let item_name = qualify(&cur, &seg);
        if let Some(item) = world.items.get(&item_name) {
            if !can_access_item(item, access_from) {
                return Err(LangError::new(format!(
                    "{} {item_name:?} is private and cannot be accessed from {}",
                    item.kind.describe(),
                    display_module(access_from)
                )));
            }
            if !queue.is_empty() {
                return Ok(None);
            }
            return Ok(Some(Resolved::Item {
                name: item_name,
                owner: item.owner.clone(),
                kind: item.kind,
            }));
        }
        return Ok(None);
    }
    Ok(Some(Resolved::Module(cur)))
}

fn resolve_ref(
    world: &World,
    segs: &[String],
    ctx: &str,
) -> Result<Option<Resolved>, LangError> {
    if segs.is_empty() {
        return Ok(None);
    }
    let mut idx = 0usize;
    let mut base: Option<String> = None;
    if segs[idx] == "crate" {
        let rest = &segs[idx + 1..];
        if rest.is_empty() {
            return Ok(Some(Resolved::Module(String::new())));
        }
        return walk_relative(world, "", rest, ctx);
    }
    if segs[idx] == "self" {
        base = Some(ctx.to_string());
        idx += 1;
    } else {
        let mut saw_super = false;
        let mut cur = ctx.to_string();
        while idx < segs.len() && segs[idx] == "super" {
            cur = module_parent(&cur)?;
            idx += 1;
            saw_super = true;
        }
        if saw_super {
            base = Some(cur);
        }
    }
    if let Some(base) = base {
        let rest = &segs[idx..];
        if rest.is_empty() {
            return Ok(Some(Resolved::Module(base)));
        }
        return walk_relative(world, &base, rest, ctx);
    }
    let rest = &segs[idx..];
    if ctx.is_empty() {
        return walk_relative(world, "", rest, ctx);
    }
    let first = &rest[0];
    let local_child = qualify(ctx, first);
    let has_local = world.modules.contains(&local_child)
        || world.items.contains_key(&local_child)
        || world
            .aliases
            .get(ctx)
            .map(|m| m.contains_key(first))
            .unwrap_or(false);
    if has_local {
        walk_relative(world, ctx, rest, ctx)
    } else {
        walk_relative(world, "", rest, ctx)
    }
}

fn resolve_semantic(
    world: &World,
    path: &str,
    ctx: &str,
    expected: &[ItemKind],
    what: &str,
) -> Result<String, LangError> {
    let segs = split_name(path);
    match resolve_ref(world, &segs, ctx)? {
        Some(Resolved::Item { name, kind, .. }) => {
            if expected.contains(&kind) {
                Ok(name)
            } else {
                Err(LangError::new(format!(
                    "{what} {path:?} resolves to {} {name:?}, expected {}",
                    kind.describe(),
                    expected.iter().map(|k| k.describe()).collect::<Vec<_>>().join("/")
                )))
            }
        }
        Some(Resolved::Module(module)) => Err(LangError::new(format!(
            "{what} {path:?} refers to module {}, not an item",
            display_module(&module)
        ))),
        None => {
            if segs.len() == 1 {
                // 根作用域声明或不带模块前缀的语义名由分析器校验。
                Ok(path.to_string())
            } else {
                Err(LangError::new(format!(
                    "{what} {path:?} cannot be resolved in module {}",
                    display_module(ctx)
                )))
            }
        }
    }
}

/// 解析区域引用，并按区域所属模块推导默认字段：
/// 模块 `m` 的区域默认使用 `m.flow`（若声明了该字段），否则回退到全局 `flow`。
fn resolve_region_and_default_field(
    world: &World,
    region: &str,
    ctx: &str,
) -> Result<(String, Option<String>), LangError> {
    let segs = split_name(region);
    match resolve_ref(world, &segs, ctx)? {
        Some(Resolved::Item { name, kind, owner, .. }) if kind == ItemKind::Region => {
            // 根层级保留历史行为：省略 on F 仍由分析器/运行时默认到 flow。
            if owner.is_empty() {
                return Ok((name, None));
            }
            let candidate = qualify(&owner, "flow");
            let mut default_field = None;
            if let Some(item) = world
                .items
                .get(&candidate)
                .filter(|item| item.kind == ItemKind::Field)
            {
                if !can_access_item(item, ctx) {
                    return Err(LangError::new(format!(
                        "field {candidate:?} is private and cannot be used as the default field of region {name:?} from {}",
                        display_module(ctx)
                    )));
                }
                default_field = Some(candidate);
            }
            Ok((name, default_field))
        }
        Some(Resolved::Item { name, kind, .. }) => Err(LangError::new(format!(
            "region {region:?} resolves to {} {name:?}, expected region",
            kind.describe()
        ))),
        Some(Resolved::Module(module)) => Err(LangError::new(format!(
            "region {region:?} refers to module {}",
            display_module(&module)
        ))),
        None => {
            if segs.len() == 1 {
                let candidate = "flow".to_string();
                let exists = world
                    .items
                    .get(&candidate)
                    .map(|item| item.kind == ItemKind::Field)
                    .unwrap_or(false);
                Ok((region.to_string(), exists.then_some(candidate)))
            } else {
                Err(LangError::new(format!(
                    "region {region:?} cannot be resolved in module {}",
                    display_module(ctx)
                )))
            }
        }
    }
}

fn resolve_explicit_or_default_field(
    world: &World,
    field: &Option<String>,
    default_field: &Option<String>,
    ctx: &str,
) -> Result<Option<String>, LangError> {
    match field {
        Some(f) => Ok(Some(resolve_semantic(
            world,
            f,
            ctx,
            &[ItemKind::Field],
            "field",
        )?)),
        None => Ok(default_field.clone()),
    }
}

struct Rewriter<'a> {
    world: &'a World,
}

impl<'a> Rewriter<'a> {
    fn expr(&self, expr: &Expr, ctx: &str, locals: &[BTreeSet<String>]) -> Result<Expr, LangError> {
        match expr {
            Expr::Number(v, l) => Ok(Expr::Number(v.clone(), *l)),
            Expr::String(v, l) => Ok(Expr::String(v.clone(), *l)),
            Expr::Kappa(l) => Ok(Expr::Kappa(*l)),
            Expr::Cost(l) => Ok(Expr::Cost(*l)),
            Expr::Steps(l) => Ok(Expr::Steps(*l)),
            Expr::Array(items, l) => {
                let mut out = Vec::with_capacity(items.len());
                for item in items {
                    out.push(self.expr(item, ctx, locals)?);
                }
                Ok(Expr::Array(out, *l))
            }
            Expr::Struct { name, fields, line } => {
                let mut out = Vec::with_capacity(fields.len());
                for (k, v) in fields {
                    out.push((k.clone(), self.expr(v, ctx, locals)?));
                }
                Ok(Expr::Struct { name: name.clone(), fields: out, line: *line })
            }
            Expr::Var(name, l) => {
                if is_local(locals, name) {
                    return Ok(Expr::Var(name.clone(), *l));
                }
                let segs = split_name(name);
                match resolve_ref(self.world, &segs, ctx)? {
                    Some(Resolved::Item { name: resolved, kind, .. }) => {
                        if matches!(kind, ItemKind::Let | ItemKind::Phase) {
                            Ok(Expr::Var(resolved, *l))
                        } else {
                            Err(LangError::at(
                                *l,
                                format!("{} {resolved:?} cannot be used as a value", kind.describe()),
                            ))
                        }
                    }
                    Some(Resolved::Module(module)) => Err(LangError::at(
                        *l,
                        format!("module {} cannot be used as a value", display_module(&module)),
                    )),
                    None => {
                        if segs.len() == 1 {
                            Ok(Expr::Var(name.clone(), *l))
                        } else {
                            Err(LangError::at(
                                *l,
                                format!("path {name:?} cannot be resolved in module {}", display_module(ctx)),
                            ))
                        }
                    }
                }
            }
            Expr::Field(name, l) => {
                let resolved = resolve_semantic(
                    self.world,
                    name,
                    ctx,
                    &[ItemKind::Field],
                    "field",
                )?;
                Ok(Expr::Field(resolved, *l))
            }
            Expr::Mu(name, l) => {
                let resolved = resolve_semantic(self.world, name, ctx, &[ItemKind::Mu], "mu state")?;
                Ok(Expr::Mu(resolved, *l))
            }
            Expr::MassFactor(name, l) => {
                let resolved = resolve_semantic(self.world, name, ctx, &[ItemKind::Mu], "massfactor")?;
                Ok(Expr::MassFactor(resolved, *l))
            }
            Expr::Rci(name, l) => {
                let resolved = resolve_semantic(self.world, name, ctx, &[ItemKind::Mu], "rci")?;
                Ok(Expr::Rci(resolved, *l))
            }
            Expr::Energy { region, field_name, line } => {
                let (region, default_field) =
                    resolve_region_and_default_field(self.world, region, ctx)?;
                Ok(Expr::Energy {
                    region,
                    field_name: resolve_explicit_or_default_field(
                        self.world,
                        field_name,
                        &default_field,
                        ctx,
                    )?,
                    line: *line,
                })
            }
            Expr::Progress { region, source, field_name, line } => {
                let (region, default_field) =
                    resolve_region_and_default_field(self.world, region, ctx)?;
                Ok(Expr::Progress {
                    region,
                    source: resolve_semantic(
                        self.world,
                        source,
                        ctx,
                        &[ItemKind::Snapshot],
                        "snapshot",
                    )?,
                    field_name: resolve_explicit_or_default_field(
                        self.world,
                        field_name,
                        &default_field,
                        ctx,
                    )?,
                    line: *line,
                })
            }
            Expr::Index { target, index, line } => Ok(Expr::Index {
                target: Box::new(self.expr(target, ctx, locals)?),
                index: Box::new(self.expr(index, ctx, locals)?),
                line: *line,
            }),
            Expr::FieldAccess { target, field, line } => {
                // 仅当点分链根部是模块路径（而非局部值）时才做模块解析；
                // 结构体字段访问保持运行时语义。
                let mut chain: Vec<String> = vec![field.clone()];
                let mut root = target.as_ref();
                while let Expr::FieldAccess { target: inner, field: f, .. } = root {
                    chain.push(f.clone());
                    root = inner.as_ref();
                }
                chain.reverse();
                if let Expr::Var(root_name, _) = root {
                    if is_local(locals, root_name) {
                        return self.rewrite_plain_field(target, field, line, ctx, locals);
                    }
                    let mut full = vec![root_name.clone()];
                    full.extend(chain.clone());
                    // 先尝试完整路径，再寻找最长的可解析模块成员前缀。
                    if let Some(resolved) = resolve_ref(self.world, &full, ctx)? {
                        match resolved {
                            Resolved::Module(module) => {
                                return Err(LangError::at(
                                    *line,
                                    format!(
                                        "module {} has no member {:?}",
                                        display_module(&module),
                                        chain.last().cloned().unwrap_or_default()
                                    ),
                                ));
                            }
                            Resolved::Item { name, kind, .. } => {
                                if matches!(kind, ItemKind::Let | ItemKind::Phase) {
                                    return Ok(Expr::Var(name, *line));
                                }
                                return Err(LangError::at(
                                    *line,
                                    format!("{} {name:?} cannot be used as a value", kind.describe()),
                                ));
                            }
                        }
                    }
                    let mut resolved_prefix: Option<(usize, String)> = None;
                    for k in (1..full.len()).rev() {
                        if let Some(res) = resolve_ref(self.world, &full[..k], ctx)? {
                            match res {
                                Resolved::Item { name, kind, .. } => {
                                    if matches!(kind, ItemKind::Let | ItemKind::Phase) {
                                        resolved_prefix = Some((k, name));
                                    } else {
                                        return Err(LangError::at(
                                            *line,
                                            format!("{} {name:?} cannot have a field access", kind.describe()),
                                        ));
                                    }
                                    break;
                                }
                                Resolved::Module(_) => {
                                    return Err(LangError::at(
                                        *line,
                                        format!("path {:?} does not name a module member", full.join(".")),
                                    ));
                                }
                            }
                        }
                    }
                    if let Some((k, name)) = resolved_prefix {
                        let mut rebuilt = Expr::Var(name, *line);
                        for seg in &full[k..] {
                            rebuilt = Expr::FieldAccess {
                                target: Box::new(rebuilt),
                                field: seg.clone(),
                                line: *line,
                            };
                        }
                        return Ok(rebuilt);
                    }
                    return Err(LangError::at(
                        *line,
                        format!("path {:?} cannot be resolved in module {}", full.join("."), display_module(ctx)),
                    ));
                }
                self.rewrite_plain_field(target, field, line, ctx, locals)
            }
            Expr::Neg(inner, l) => Ok(Expr::Neg(Box::new(self.expr(inner, ctx, locals)?), *l)),
            Expr::Binary { op, left, right, line } => Ok(Expr::Binary {
                op: *op,
                left: Box::new(self.expr(left, ctx, locals)?),
                right: Box::new(self.expr(right, ctx, locals)?),
                line: *line,
            }),
            Expr::Call { name, args, line } => {
                let mut new_args = Vec::with_capacity(args.len());
                for arg in args {
                    new_args.push(self.expr(arg, ctx, locals)?);
                }
                let segs = split_name(name);
                match resolve_ref(self.world, &segs, ctx)? {
                    Some(Resolved::Item { name: resolved, kind, .. }) => {
                        if kind != ItemKind::Function {
                            return Err(LangError::at(
                                *line,
                                format!("{} {resolved:?} is not callable", kind.describe()),
                            ));
                        }
                        Ok(Expr::Call { name: resolved, args: new_args, line: *line })
                    }
                    Some(Resolved::Module(module)) => Err(LangError::at(
                        *line,
                        format!("module {} is not callable", display_module(&module)),
                    )),
                    None => {
                        if segs.len() == 1 {
                            // 内建函数、顶层函数或未知名，交由分析器/编译器判定。
                            Ok(Expr::Call { name: name.clone(), args: new_args, line: *line })
                        } else {
                            Err(LangError::at(
                                *line,
                                format!(
                                    "cannot resolve function {name:?} in module {}",
                                    display_module(ctx)
                                ),
                            ))
                        }
                    }
                }
            }
        }
    }

    fn rewrite_plain_field(
        &self,
        target: &Expr,
        field: &str,
        line: &usize,
        ctx: &str,
        locals: &[BTreeSet<String>],
    ) -> Result<Expr, LangError> {
        Ok(Expr::FieldAccess {
            target: Box::new(self.expr(target, ctx, locals)?),
            field: field.to_string(),
            line: *line,
        })
    }

    fn bool(
        &self,
        b: &BoolExpr,
        ctx: &str,
        locals: &[BTreeSet<String>],
    ) -> Result<BoolExpr, LangError> {
        match b {
            BoolExpr::Compare { left, op, right, line } => Ok(BoolExpr::Compare {
                left: self.expr(left, ctx, locals)?,
                op: *op,
                right: self.expr(right, ctx, locals)?,
                line: *line,
            }),
            BoolExpr::Truthy { expr, line } => Ok(BoolExpr::Truthy {
                expr: self.expr(expr, ctx, locals)?,
                line: *line,
            }),
            BoolExpr::Not(inner, line) => {
                Ok(BoolExpr::Not(Box::new(self.bool(inner, ctx, locals)?), *line))
            }
            BoolExpr::And(a, b, line) => Ok(BoolExpr::And(
                Box::new(self.bool(a, ctx, locals)?),
                Box::new(self.bool(b, ctx, locals)?),
                *line,
            )),
            BoolExpr::Or(a, b, line) => Ok(BoolExpr::Or(
                Box::new(self.bool(a, ctx, locals)?),
                Box::new(self.bool(b, ctx, locals)?),
                *line,
            )),
        }
    }

    fn block(
        &self,
        stmts: &[Stmt],
        ctx: &str,
        locals: &mut Vec<BTreeSet<String>>,
    ) -> Result<Vec<Stmt>, LangError> {
        let mut out = Vec::with_capacity(stmts.len());
        for st in stmts {
            out.push(self.local_stmt(st, ctx, locals)?);
        }
        Ok(out)
    }

    fn local_stmt(
        &self,
        st: &Stmt,
        ctx: &str,
        locals: &mut Vec<BTreeSet<String>>,
    ) -> Result<Stmt, LangError> {
        match st {
            Stmt::Export { inner, .. } => self.local_stmt(inner, ctx, locals),
            Stmt::Use { line, .. } => Err(LangError::at(*line, "use is only allowed at module or top level")),
            Stmt::Module { name, line, .. } => {
                Err(LangError::at(*line, format!("module {name:?} is only allowed at top or module level")))
            }
            Stmt::Import { path, line } => Err(LangError::at(*line, format!("unresolved import {path:?}"))),
            Stmt::FnDef(f) => Err(LangError::at(f.line, format!("function {:?} cannot be nested", f.name))),
            Stmt::Let { name, expr, line } => {
                let rewritten = self.expr(expr, ctx, locals)?;
                declare_local(locals, name);
                Ok(Stmt::Let { name: name.clone(), expr: rewritten, line: *line })
            }
            Stmt::PhaseDecl { name, expr, direction, line } => {
                let rewritten = self.expr(expr, ctx, locals)?;
                let dir = match direction {
                    Some(d) => Some(self.expr(d, ctx, locals)?),
                    None => None,
                };
                declare_local(locals, name);
                Ok(Stmt::PhaseDecl { name: name.clone(), expr: rewritten, direction: dir, line: *line })
            }
            Stmt::ShiftPhase { name, delta, line } => {
                let target = self.local_var_target(name, ctx, locals, *line, Some(&[ItemKind::Phase, ItemKind::Let]), "phase shift target")?;
                Ok(Stmt::ShiftPhase {
                    name: target,
                    delta: self.expr(delta, ctx, locals)?,
                    line: *line,
                })
            }
            Stmt::Set { name, expr, line } => {
                let target = self.local_var_target(name, ctx, locals, *line, Some(&[ItemKind::Let, ItemKind::Phase]), "assignment target")?;
                Ok(Stmt::Set { name: target, expr: self.expr(expr, ctx, locals)?, line: *line })
            }
            Stmt::SetField { name, expr, line } => Ok(Stmt::SetField {
                name: resolve_semantic(self.world, name, ctx, &[ItemKind::Field], "field")?,
                expr: self.expr(expr, ctx, locals)?,
                line: *line,
            }),
            Stmt::Flatten { region, field_name, line } => {
                let (region, default_field) =
                    resolve_region_and_default_field(self.world, region, ctx)?;
                Ok(Stmt::Flatten {
                    region,
                    field_name: resolve_explicit_or_default_field(
                        self.world,
                        field_name,
                        &default_field,
                        ctx,
                    )?,
                    line: *line,
                })
            }
            Stmt::UpdateMu { mu, region, snapshot, field_name, line } => {
                let (region, default_field) =
                    resolve_region_and_default_field(self.world, region, ctx)?;
                Ok(Stmt::UpdateMu {
                    mu: resolve_semantic(self.world, mu, ctx, &[ItemKind::Mu], "mu state")?,
                    region,
                    snapshot: resolve_semantic(
                        self.world,
                        snapshot,
                        ctx,
                        &[ItemKind::Snapshot],
                        "snapshot",
                    )?,
                    field_name: resolve_explicit_or_default_field(
                        self.world,
                        field_name,
                        &default_field,
                        ctx,
                    )?,
                    line: *line,
                })
            }
            Stmt::Print { expr, line } => Ok(Stmt::Print { expr: self.expr(expr, ctx, locals)?, line: *line }),
            Stmt::Assert { cond, line } => Ok(Stmt::Assert { cond: self.bool(cond, ctx, locals)?, line: *line }),
            Stmt::AssertField { name, op, values, line } => Ok(Stmt::AssertField {
                name: resolve_semantic(self.world, name, ctx, &[ItemKind::Field], "field")?,
                op: op.clone(),
                values: values.clone(),
                line: *line,
            }),
            Stmt::Repeat { count, body, line } => {
                let mut scope = locals.clone();
                scope.push(BTreeSet::new());
                let body = self.block(body, ctx, &mut scope)?;
                Ok(Stmt::Repeat { count: *count, body, line: *line })
            }
            Stmt::For { var, start, end, inclusive, body, line } => {
                let start = self.expr(start, ctx, locals)?;
                let end = self.expr(end, ctx, locals)?;
                let mut scope = locals.clone();
                scope.push(singleton(var));
                let body = self.block(body, ctx, &mut scope)?;
                Ok(Stmt::For { var: var.clone(), start, end, inclusive: *inclusive, body, line: *line })
            }
            Stmt::ForEach { var, iterable, body, line } => {
                let iterable = self.expr(iterable, ctx, locals)?;
                let mut scope = locals.clone();
                scope.push(singleton(var));
                let body = self.block(body, ctx, &mut scope)?;
                Ok(Stmt::ForEach { var: var.clone(), iterable, body, line: *line })
            }
            Stmt::If { cond, then_body, else_body, line } => {
                let cond = self.bool(cond, ctx, locals)?;
                let mut then_scope = locals.clone();
                then_scope.push(BTreeSet::new());
                let then_body = self.block(then_body, ctx, &mut then_scope)?;
                let mut else_scope = locals.clone();
                else_scope.push(BTreeSet::new());
                let else_body = self.block(else_body, ctx, &mut else_scope)?;
                Ok(Stmt::If { cond, then_body, else_body, line: *line })
            }
            Stmt::While { cond, body, line } => {
                let cond = self.bool(cond, ctx, locals)?;
                let mut scope = locals.clone();
                scope.push(BTreeSet::new());
                let body = self.block(body, ctx, &mut scope)?;
                Ok(Stmt::While { cond, body, line: *line })
            }
            Stmt::Break { line } => Ok(Stmt::Break { line: *line }),
            Stmt::Continue { line } => Ok(Stmt::Continue { line: *line }),
            Stmt::Return { expr, line } => Ok(Stmt::Return { expr: self.expr(expr, ctx, locals)?, line: *line }),
            Stmt::FieldDecl { .. }
            | Stmt::RegionDecl { .. }
            | Stmt::SnapshotDecl { .. }
            | Stmt::MuDecl { .. }
            | Stmt::ParamDecl { .. } => Err(LangError::at(
                st.line(),
                "declarations are only allowed at top or module level",
            )),
        }
    }

    fn local_var_target(
        &self,
        name: &str,
        ctx: &str,
        locals: &[BTreeSet<String>],
        line: usize,
        expected: Option<&[ItemKind]>,
        what: &str,
    ) -> Result<String, LangError> {
        if is_local(locals, name) {
            return Ok(name.to_string());
        }
        let segs = split_name(name);
        match resolve_ref(self.world, &segs, ctx)? {
            Some(Resolved::Item { name: resolved, kind, .. }) => {
                if let Some(expected) = expected {
                    if !expected.contains(&kind) {
                        return Err(LangError::at(
                            line,
                            format!("{what} {name:?} resolves to {} {resolved:?}", kind.describe()),
                        ));
                    }
                }
                Ok(resolved)
            }
            Some(Resolved::Module(module)) => Err(LangError::at(
                line,
                format!("{what} {name:?} refers to module {}", display_module(&module)),
            )),
            None => {
                if segs.len() == 1 {
                    Ok(name.to_string())
                } else {
                    Err(LangError::at(
                        line,
                        format!("{what} {name:?} cannot be resolved in module {}", display_module(ctx)),
                    ))
                }
            }
        }
    }
}

fn singleton(s: &str) -> BTreeSet<String> {
    let mut set = BTreeSet::new();
    set.insert(s.to_string());
    set
}

fn declare_local(locals: &mut [BTreeSet<String>], name: &str) {
    if let Some(last) = locals.last_mut() {
        last.insert(name.to_string());
    }
}

fn is_local(locals: &[BTreeSet<String>], name: &str) -> bool {
    locals.iter().any(|s| s.contains(name))
}

fn flatten_stmts(
    stmts: &[Stmt],
    ctx: &str,
    world: &World,
    out: &mut Vec<Stmt>,
) -> Result<(), LangError> {
    let rewriter = Rewriter { world };
    for original in stmts {
        let (st, _public) = unwrap_export(original);
        match st {
            Stmt::Module { name, body, .. } => {
                let full = qualify(ctx, name);
                flatten_stmts(body, &full, world, out)?;
            }
            Stmt::Use { .. } => {}
            Stmt::Import { path, line } => {
                return Err(LangError::at(*line, format!("unresolved import {path:?}")));
            }
            Stmt::FnDef(f) => {
                let name = qualify(ctx, &f.name);
                let mut locals = vec![{
                    let mut set = BTreeSet::new();
                    for p in &f.params {
                        set.insert(p.clone());
                    }
                    set
                }];
                locals.push(BTreeSet::new());
                let body = rewriter.block(&f.body, ctx, &mut locals)?;
                out.push(Stmt::FnDef(Function {
                    name,
                    params: f.params.clone(),
                    body,
                    line: f.line,
                }));
            }
            Stmt::Let { name, expr, line } => {
                let new_name = qualify(ctx, name);
                let new_expr = rewriter.expr(expr, ctx, &[])?;
                out.push(Stmt::Let { name: new_name, expr: new_expr, line: *line });
            }
            Stmt::PhaseDecl { name, expr, direction, line } => {
                let new_name = qualify(ctx, name);
                let new_expr = rewriter.expr(expr, ctx, &[])?;
                let new_dir = match direction {
                    Some(d) => Some(rewriter.expr(d, ctx, &[])?),
                    None => None,
                };
                out.push(Stmt::PhaseDecl {
                    name: new_name,
                    expr: new_expr,
                    direction: new_dir,
                    line: *line,
                });
            }
            Stmt::MuDecl { name, value, line } => {
                out.push(Stmt::MuDecl { name: qualify(ctx, name), value: value.clone(), line: *line });
            }
            Stmt::ParamDecl { name, value, line } => {
                out.push(Stmt::ParamDecl { name: name.clone(), value: value.clone(), line: *line });
            }
            Stmt::FieldDecl { name, values, line } => {
                out.push(Stmt::FieldDecl { name: qualify(ctx, name), values: values.clone(), line: *line });
            }
            Stmt::RegionDecl { name, indices, line } => {
                out.push(Stmt::RegionDecl { name: qualify(ctx, name), indices: indices.clone(), line: *line });
            }
            Stmt::SnapshotDecl { name, source, line } => {
                let source = resolve_semantic(world, source, ctx, &[ItemKind::Field], "snapshot source field")?;
                out.push(Stmt::SnapshotDecl { name: qualify(ctx, name), source, line: *line });
            }
            Stmt::Export { inner, .. } => {
                flatten_stmts(std::slice::from_ref(inner.as_ref()), ctx, world, out)?;
            }
            other => {
                if !ctx.is_empty() {
                    return Err(LangError::at(
                        other.line(),
                        "modules may only contain declarations, nested modules, and use statements",
                    ));
                }
                out.push(rewriter.local_stmt(other, ctx, &mut Vec::new())?);
            }
        }
    }
    Ok(())
}
