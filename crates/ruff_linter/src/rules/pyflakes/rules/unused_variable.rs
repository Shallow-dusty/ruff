use itertools::Itertools;
use rustc_hash::FxHashSet;

use ruff_macros::{ViolationMetadata, derive_message_formats};
use ruff_python_ast::helpers::{contains_effect, is_stub_body};
use ruff_python_ast::token::parenthesized_range;
use ruff_python_ast::token::{TokenKind, Tokens};
use ruff_python_ast::visitor::{Visitor, walk_comprehension, walk_expr, walk_stmt};
use ruff_python_ast::{self as ast, AnyParameterRef, ExceptHandler, Expr, Stmt};
use ruff_python_semantic::analyze::typing::find_binding_value;
use ruff_python_semantic::{Binding, BindingId, BindingKind, ScopeId, SemanticModel};
use ruff_text_size::{Ranged, TextRange, TextSize};

use crate::checkers::ast::Checker;
use crate::codes::Category;
use crate::fix::edits::delete_stmt;
use crate::{Edit, Fix, FixAvailability, Violation};

/// ## What it does
/// Checks for the presence of unused variables in function scopes.
///
/// ## Why is this bad?
/// A variable that is defined but not used is likely a mistake, and should
/// be removed to avoid confusion.
///
/// If a variable is intentionally defined-but-not-used, it should be
/// prefixed with an underscore, or some other value that adheres to the
/// [`lint.dummy-variable-rgx`] pattern.
///
/// This rule ignores the following variables, which debuggers and traceback
/// tools read from the function's local variables at runtime:
/// `__tracebackhide__`, `__traceback_hide__`, `__traceback_info__`,
/// `__traceback_supplement__`, and `__debuggerskip__`.
///
/// ## Example
/// ```python
/// def foo():
///     x = 1
///     y = 2
///     return x
/// ```
///
/// Use instead:
/// ```python
/// def foo():
///     x = 1
///     return x
/// ```
///
/// ## Fix safety
///
/// This rule's fix is marked as unsafe because removing an unused variable assignment may
/// delete comments that are attached to the assignment. Removing an exception
/// target that shadows another binding is also unsafe: Python clears the target
/// at the end of the handler, which can affect subsequent name lookups.
///
/// ## See also
///
/// This rule does not apply to bindings in unpacked assignments (e.g. `x, y = 1, 2`). See
/// [`unused-unpacked-variable`][RUF059] for this case.
///
/// ## Options
/// - `lint.dummy-variable-rgx`
///
/// [RUF059]: https://docs.astral.sh/ruff/rules/unused-unpacked-variable/
#[derive(ViolationMetadata)]
#[violation_metadata(stable_since = "v0.0.22", category = Category::Correctness)]
pub(crate) struct UnusedVariable {
    pub name: String,
}

impl Violation for UnusedVariable {
    const FIX_AVAILABILITY: FixAvailability = FixAvailability::Sometimes;

    #[derive_message_formats]
    fn message(&self) -> String {
        let UnusedVariable { name } = self;
        format!("Local variable `{name}` is assigned to but never used")
    }

    fn fix_title(&self) -> Option<String> {
        let UnusedVariable { name } = self;
        Some(format!("Remove assignment to unused variable `{name}`"))
    }
}

pub(crate) fn unused_exception_target(
    checker: &Checker,
    binding_id: BindingId,
    binding: &Binding,
    nonlocal_scope: Option<ScopeId>,
) {
    let name = binding.name(checker.source());
    if binding.is_used() || checker.settings().dummy_variable_rgx.is_match(name) {
        return;
    }

    let semantic = checker.semantic();
    let scope = &semantic.scopes[binding.scope];
    let handler = binding.statement(semantic).and_then(|stmt| {
        let handlers = &stmt.as_try_stmt()?.handlers;
        let index = handlers.partition_point(|handler| handler.end() <= binding.start());
        let ExceptHandler::ExceptHandler(handler) = handlers.get(index)?;
        (handler.name.as_ref()?.range() == binding.range()).then_some(handler)
    });

    if let Some(handler) = handler
        && !is_stub_body(&handler.body)
    {
        let target_scope = if binding.is_global() {
            ScopeId::global()
        } else {
            nonlocal_scope.unwrap_or(binding.scope)
        };

        let mut loads = ExceptionTargetLoads {
            semantic,
            name,
            target_scope,
            defer_annotations: checker.target_version().defers_annotations()
                && !semantic.future_annotations_or_stub(),
            in_deferred_code: false,
            found: false,
            seen: FxHashSet::default(),
            pending: Vec::new(),
        };
        loads.visit_body(&handler.body);
        loads.in_deferred_code = true;
        while !loads.found {
            match loads.pending.pop() {
                Some(Evaluation::Body(body)) => loads.visit_body(body),
                Some(Evaluation::Expression(expr)) => loads.visit_expr(expr),
                Some(Evaluation::Generator(generator)) => loads.visit_generator_body(generator),
                None => break,
            }
        }
        if loads.found {
            return;
        }
    }

    // Removing `as name` also removes the implicit deletion. Keep that behavior by default
    // if the handler can overwrite another binding, or the local can mask an enclosing name.
    let fix = if binding.is_global()
        || binding.is_nonlocal()
        || semantic.shadowed_binding(binding_id).is_some()
        || scope.shadowed_binding(binding_id).is_some_and(|id| {
            let binding = semantic.binding(id);
            // Deletion and exception cleanup both follow an earlier binding. That
            // binding can still be live along a path that skipped the deletion.
            !binding.kind.is_builtin()
        }) {
        Fix::unsafe_edit
    } else {
        Fix::safe_edit
    };

    checker
        .report_diagnostic(
            UnusedVariable {
                name: name.to_string(),
            },
            binding.range(),
        )
        .try_set_fix(|| {
            crate::rules::pyflakes::fixes::remove_exception_handler_assignment(
                binding,
                checker.source_tokens(),
            )
            .map(fix)
        });
}

enum Evaluation<'a> {
    Body(&'a [Stmt]),
    Expression(&'a Expr),
    Generator(&'a ast::ExprGenerator),
}

/// Find late-bound reads reached from the handler body. Resolving a deferred read normally
/// finds another binding in the same scope, because the exception target has already been
/// cleared. Start at the evaluation site instead: defining a function, annotation, or type
/// alias does not evaluate its body or value.
struct ExceptionTargetLoads<'a> {
    semantic: &'a SemanticModel<'a>,
    name: &'a str,
    target_scope: ScopeId,
    defer_annotations: bool,
    in_deferred_code: bool,
    found: bool,
    seen: FxHashSet<(BindingId, EvaluationKind)>,
    pending: Vec<Evaluation<'a>>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum EvaluationKind {
    Call(CallKind),
    Annotations,
    AliasValue,
    Resume(ResumeKind),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum CallKind {
    Direct,
    Resumed(ResumeKind),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum ResumeKind {
    Await,
    Iterate,
    AsyncIterate,
}

impl ResumeKind {
    fn iteration(is_async: bool) -> Self {
        if is_async {
            Self::AsyncIterate
        } else {
            Self::Iterate
        }
    }
}

impl CallKind {
    /// Match the operation that enters the body, rather than just creating a generator
    /// or coroutine object.
    fn executes(self, is_async: bool, has_yield: bool) -> bool {
        self == match (is_async, has_yield) {
            (false, false) => Self::Direct,
            (true, false) => Self::Resumed(ResumeKind::Await),
            (false, true) => Self::Resumed(ResumeKind::Iterate),
            (true, true) => Self::Resumed(ResumeKind::AsyncIterate),
        }
    }
}

impl<'a> ExceptionTargetLoads<'a> {
    fn evaluate(&mut self, expr: &'a Expr, kind: EvaluationKind) {
        let mut expr = expr;
        while let Expr::Name(name) = expr {
            let Some(id) = self.semantic.resolve_name(name) else {
                return;
            };
            if !self.seen.insert((id, kind)) {
                return;
            }
            let binding = self.semantic.binding(id);
            match (kind, binding.statement(self.semantic)) {
                (EvaluationKind::Call(call_kind), Some(Stmt::FunctionDef(function)))
                    if binding.kind.is_function_definition() =>
                {
                    let mut yields = YieldFinder::default();
                    yields.visit_body(&function.body);
                    if call_kind.executes(function.is_async, yields.found) {
                        self.pending.push(Evaluation::Body(&function.body));
                    }
                    return;
                }
                (EvaluationKind::Annotations, Some(Stmt::FunctionDef(function)))
                    if binding.kind.is_function_definition() && self.defer_annotations =>
                {
                    self.pending.extend(
                        function
                            .parameters
                            .iter()
                            .filter_map(AnyParameterRef::annotation)
                            .chain(function.returns.as_deref())
                            .map(Evaluation::Expression),
                    );
                    return;
                }
                (EvaluationKind::Annotations, Some(Stmt::ClassDef(class)))
                    if self.defer_annotations
                        && matches!(binding.kind, BindingKind::ClassDefinition(_)) =>
                {
                    self.pending.extend(
                        class
                            .body
                            .iter()
                            .filter_map(Stmt::as_ann_assign_stmt)
                            .filter(|stmt| stmt.simple)
                            .map(|stmt| Evaluation::Expression(&stmt.annotation)),
                    );
                    return;
                }
                (EvaluationKind::AliasValue, Some(Stmt::TypeAlias(alias))) => {
                    self.pending.push(Evaluation::Expression(&alias.value));
                    return;
                }
                _ => {}
            }
            let Some(value) = find_binding_value(binding, self.semantic) else {
                return;
            };
            expr = value;
        }
        match (kind, expr) {
            (EvaluationKind::Call(call_kind), Expr::Lambda(lambda)) => {
                let mut yields = YieldFinder::default();
                yields.visit_expr(&lambda.body);
                if call_kind.executes(false, yields.found) {
                    self.pending.push(Evaluation::Expression(&lambda.body));
                }
            }
            (EvaluationKind::Resume(resume), Expr::Call(call)) => {
                if resume == ResumeKind::Await
                    && self.is_builtin_call(&call.func, "anext")
                    && let [arg, ..] = call.arguments.args.as_ref()
                {
                    self.resume(arg, ResumeKind::AsyncIterate);
                } else {
                    self.evaluate(&call.func, EvaluationKind::Call(CallKind::Resumed(resume)));
                }
            }
            (
                EvaluationKind::Resume(ResumeKind::Iterate | ResumeKind::AsyncIterate),
                Expr::Generator(generator),
            ) => {
                self.pending.push(Evaluation::Generator(generator));
            }
            _ => {}
        }
    }

    fn resume(&mut self, expr: &'a Expr, kind: ResumeKind) {
        self.evaluate(expr, EvaluationKind::Resume(kind));
    }

    fn is_builtin_call(&self, expr: &Expr, builtin: &str) -> bool {
        self.semantic.resolve_qualified_name(expr).is_some_and(
            |name| matches!(name.segments(), ["" | "builtins", member] if *member == builtin),
        )
    }

    fn reads_target(&self, name: &ast::ExprName) -> bool {
        if let Some(id) = self.semantic.resolve_name(name) {
            let binding = self.semantic.binding(id);
            return if binding.is_global() {
                self.target_scope.is_global()
            } else {
                binding.scope == self.target_scope
            };
        }
        // Without a prior value, the deferred load can resolve to the cleanup marker.
        // Ruff records that reference but does not resolve the name to a live binding.
        self.semantic.scopes[self.target_scope]
            .get(self.name)
            .map(|id| self.semantic.binding(id))
            .filter(|binding| matches!(binding.kind, BindingKind::UnboundException(None)))
            .is_some_and(|binding| {
                binding
                    .references()
                    .any(|id| self.semantic.reference(id).range() == name.range)
            })
    }

    fn visit_generator_body(&mut self, generator: &'a ast::ExprGenerator) {
        if let Some((first, rest)) = generator.generators.split_first() {
            // Creation evaluated the first iterable, but did not advance it.
            self.resume(&first.iter, ResumeKind::iteration(first.is_async));
            self.visit_expr(&first.target);
            for condition in &first.ifs {
                self.visit_expr(condition);
            }
            for comprehension in rest {
                self.visit_comprehension(comprehension);
            }
        }
        self.visit_expr(&generator.elt);
    }
}

impl<'a> Visitor<'a> for ExceptionTargetLoads<'a> {
    fn visit_stmt(&mut self, stmt: &'a Stmt) {
        if self.found {
            return;
        }
        match stmt {
            Stmt::FunctionDef(function) => {
                for decorator in &function.decorator_list {
                    self.visit_decorator(decorator);
                }
                for parameter in &*function.parameters {
                    if let Some(default) = parameter.default() {
                        self.visit_expr(default);
                    }
                }
            }
            Stmt::TypeAlias(_) => {}
            Stmt::For(for_stmt) => {
                self.resume(&for_stmt.iter, ResumeKind::iteration(for_stmt.is_async));
                walk_stmt(self, stmt);
            }
            _ => walk_stmt(self, stmt),
        }
    }

    fn visit_annotation(&mut self, _expr: &'a Expr) {}

    fn visit_comprehension(&mut self, comprehension: &'a ast::Comprehension) {
        self.resume(
            &comprehension.iter,
            ResumeKind::iteration(comprehension.is_async),
        );
        walk_comprehension(self, comprehension);
    }

    fn visit_expr(&mut self, expr: &'a Expr) {
        if self.found {
            return;
        }
        match expr {
            Expr::Name(name)
                if self.in_deferred_code && name.ctx.is_load() && name.id == self.name =>
            {
                self.found = self.reads_target(name);
            }
            Expr::Call(call) => {
                self.evaluate(&call.func, EvaluationKind::Call(CallKind::Direct));
                if let [arg, ..] = call.arguments.args.as_ref()
                    && let Some(name) = self.semantic.resolve_qualified_name(&call.func)
                    && matches!(
                        name.segments(),
                        [
                            "" | "builtins",
                            "next"
                                | "list"
                                | "tuple"
                                | "set"
                                | "frozenset"
                                | "dict"
                                | "sorted"
                                | "sum"
                                | "any"
                                | "all"
                        ]
                    )
                {
                    self.resume(arg, ResumeKind::Iterate);
                }
                walk_expr(self, expr);
            }
            Expr::Await(await_expr) => {
                self.resume(&await_expr.value, ResumeKind::Await);
                walk_expr(self, expr);
            }
            Expr::YieldFrom(yield_from) => {
                self.resume(&yield_from.value, ResumeKind::Iterate);
                walk_expr(self, expr);
            }
            Expr::Starred(starred) if starred.ctx.is_load() => {
                self.resume(&starred.value, ResumeKind::Iterate);
                walk_expr(self, expr);
            }
            Expr::Attribute(attr) => {
                match attr.attr.as_str() {
                    "__annotations__" => self.evaluate(&attr.value, EvaluationKind::Annotations),
                    "__value__" => self.evaluate(&attr.value, EvaluationKind::AliasValue),
                    _ => {}
                }
                walk_expr(self, expr);
            }
            Expr::Lambda(lambda) => {
                if let Some(parameters) = &lambda.parameters {
                    for parameter in &**parameters {
                        if let Some(default) = parameter.default() {
                            self.visit_expr(default);
                        }
                    }
                }
            }
            Expr::Generator(generator) => {
                if let Some(first) = generator.generators.first() {
                    self.visit_expr(&first.iter);
                }
            }
            _ => walk_expr(self, expr),
        }
    }
}

/// Find a `yield` in the function's own body. A nested definition's header can run in
/// the outer function, but a `yield` in the nested body does not make the outer function
/// a generator.
#[derive(Default)]
struct YieldFinder {
    found: bool,
}

impl<'a> Visitor<'a> for YieldFinder {
    fn visit_stmt(&mut self, stmt: &'a Stmt) {
        if self.found {
            return;
        }
        match stmt {
            Stmt::FunctionDef(function) => {
                for decorator in &function.decorator_list {
                    self.visit_decorator(decorator);
                }
                self.visit_parameters(&function.parameters);
                if let Some(returns) = &function.returns {
                    self.visit_annotation(returns);
                }
            }
            Stmt::ClassDef(class) => {
                for decorator in &class.decorator_list {
                    self.visit_decorator(decorator);
                }
                if let Some(arguments) = &class.arguments {
                    self.visit_arguments(arguments);
                }
            }
            _ => walk_stmt(self, stmt),
        }
    }

    fn visit_expr(&mut self, expr: &'a Expr) {
        if self.found {
            return;
        }
        match expr {
            Expr::Yield(_) | Expr::YieldFrom(_) => self.found = true,
            Expr::Lambda(lambda) => {
                if let Some(parameters) = &lambda.parameters {
                    self.visit_parameters(parameters);
                }
            }
            _ => walk_expr(self, expr),
        }
    }
}

/// Return the [`TextRange`] of the token before the next match of the predicate
fn match_token_before<F>(tokens: &Tokens, location: TextSize, f: F) -> Option<TextRange>
where
    F: Fn(TokenKind) -> bool,
{
    for (prev, current) in tokens.after(location).iter().tuple_windows() {
        if f(current.kind()) {
            return Some(prev.range());
        }
    }
    None
}

/// Return the [`TextRange`] of the token after the next match of the predicate, skipping over
/// any bracketed expressions.
fn match_token_after<F>(tokens: &Tokens, location: TextSize, f: F) -> Option<TextRange>
where
    F: Fn(TokenKind) -> bool,
{
    // Track the bracket depth.
    let mut nesting = 0u32;

    for (current, next) in tokens.after(location).iter().tuple_windows() {
        match current.kind() {
            TokenKind::Lpar | TokenKind::Lsqb | TokenKind::Lbrace => {
                nesting = nesting.saturating_add(1);
            }
            TokenKind::Rpar | TokenKind::Rsqb | TokenKind::Rbrace => {
                nesting = nesting.saturating_sub(1);
            }
            _ => {}
        }

        // If we're in nested brackets, continue.
        if nesting > 0 {
            continue;
        }

        if f(current.kind()) {
            return Some(next.range());
        }
    }
    None
}

/// Return the [`TextRange`] of the token matching the predicate or the first mismatched
/// bracket, skipping over any bracketed expressions.
fn match_token_or_closing_brace<F>(tokens: &Tokens, location: TextSize, f: F) -> Option<TextRange>
where
    F: Fn(TokenKind) -> bool,
{
    // Track the nesting level.
    let mut nesting = 0u32;

    for token in tokens.after(location) {
        match token.kind() {
            TokenKind::Lpar | TokenKind::Lsqb | TokenKind::Lbrace => {
                nesting = nesting.saturating_add(1);
            }
            TokenKind::Rpar | TokenKind::Rsqb | TokenKind::Rbrace => {
                if nesting == 0 {
                    return Some(token.range());
                }
                nesting = nesting.saturating_sub(1);
            }
            _ => {}
        }

        // If we're in nested brackets, continue.
        if nesting > 0 {
            continue;
        }

        if f(token.kind()) {
            return Some(token.range());
        }
    }
    None
}

/// Generate a [`Edit`] to remove an unused variable assignment to a [`Binding`].
fn remove_unused_variable(binding: &Binding, checker: &Checker) -> Option<Fix> {
    let node_id = binding.source?;
    let statement = checker.semantic().statement(node_id);
    let parent = checker.semantic().parent_statement(node_id);
    let isolation = Checker::isolation(checker.semantic().parent_statement_id(node_id));

    // First case: simple assignment (`x = 1`)
    if let Stmt::Assign(ast::StmtAssign { targets, value, .. }) = statement {
        if let Some(target) = targets
            .iter()
            .find(|target| binding.range() == target.range())
        {
            if target.is_name_expr() {
                return if targets.len() > 1
                    || contains_effect(value, |id| checker.semantic().has_builtin_binding(id))
                {
                    // If the expression is complex (`x = foo()`), remove the assignment,
                    // but preserve the right-hand side.
                    let start =
                        parenthesized_range(target.into(), statement.into(), checker.tokens())
                            .unwrap_or(target.range())
                            .start();
                    let end = match_token_after(checker.tokens(), target.end(), |token| {
                        token == TokenKind::Equal
                    })?
                    .start();
                    let edit = Edit::deletion(start, end);
                    Some(Fix::unsafe_edit(edit))
                } else {
                    // If (e.g.) assigning to a constant (`x = 1`), delete the entire statement.
                    let edit = delete_stmt(statement, parent, checker.locator(), checker.indexer());
                    Some(Fix::unsafe_edit(edit).isolate(isolation))
                };
            }
        } else {
            let name = binding.name(checker.source());
            let renamed = format!("_{name}");
            if checker.settings().dummy_variable_rgx.is_match(&renamed) {
                let edit = Edit::range_replacement(renamed, binding.range());

                return Some(Fix::unsafe_edit(edit).isolate(isolation));
            }
        }
    }

    // Second case: simple annotated assignment (`x: int = 1`)
    if let Stmt::AnnAssign(ast::StmtAnnAssign {
        target,
        value: Some(value),
        ..
    }) = statement
    {
        if target.is_name_expr() {
            return if contains_effect(value, |id| checker.semantic().has_builtin_binding(id)) {
                // If the expression is complex (`x = foo()`), remove the assignment,
                // but preserve the right-hand side.
                let start = statement.start();
                let end =
                    match_token_after(checker.tokens(), start, |token| token == TokenKind::Equal)?
                        .start();
                let edit = Edit::deletion(start, end);
                Some(Fix::unsafe_edit(edit))
            } else {
                // If (e.g.) assigning to a constant (`x = 1`), delete the entire statement.
                let edit = delete_stmt(statement, parent, checker.locator(), checker.indexer());
                Some(Fix::unsafe_edit(edit).isolate(isolation))
            };
        }
    }

    // Third case: with_item (`with foo() as x:`)
    if let Stmt::With(ast::StmtWith { items, .. }) = statement {
        // Find the binding that matches the given `Range`.
        // TODO(charlie): Store the `WithItem` in the `Binding`.
        for item in items {
            if let Some(optional_vars) = &item.optional_vars {
                if optional_vars.range() == binding.range() {
                    // Find the first token before the `as` keyword.
                    let start =
                        match_token_before(checker.tokens(), item.context_expr.start(), |token| {
                            token == TokenKind::As
                        })?
                        .end();

                    // Find the first colon, comma, or closing bracket after the `as` keyword.
                    let end = match_token_or_closing_brace(checker.tokens(), start, |token| {
                        token == TokenKind::Colon || token == TokenKind::Comma
                    })?
                    .start();

                    let edit = Edit::deletion(start, end);
                    return Some(Fix::unsafe_edit(edit));
                }
            }
        }
    }

    None
}

/// F841
pub(crate) fn unused_variable(checker: &Checker, name: &str, binding: &Binding) {
    if binding.is_unpacked_assignment() {
        return;
    }

    let mut diagnostic = checker.report_diagnostic(
        UnusedVariable {
            name: name.to_string(),
        },
        binding.range(),
    );
    if let Some(fix) = remove_unused_variable(binding, checker) {
        diagnostic.set_fix(fix);
    }
    // Add Unnecessary tag for unused variables
    diagnostic.add_primary_tag(ruff_db::diagnostic::DiagnosticTag::Unnecessary);
}
