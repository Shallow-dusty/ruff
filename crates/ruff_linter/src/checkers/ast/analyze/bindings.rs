use ruff_python_semantic::BindingKind;
use rustc_hash::FxHashMap;

use crate::checkers::ast::Checker;
use crate::codes::Rule;
use crate::rules::{
    flake8_import_conventions, flake8_pyi, flake8_pytest_style, flake8_return,
    flake8_type_checking, pyflakes, pylint, pyupgrade, refurb, ruff,
};

/// Run lint rules over the [`Binding`]s.
pub(crate) fn bindings(checker: &Checker) {
    if !checker.any_rule_enabled(&[
        Rule::AssignmentInAssert,
        Rule::InvalidAllFormat,
        Rule::InvalidAllObject,
        Rule::NonAsciiName,
        Rule::UnaliasedCollectionsAbcSetImport,
        Rule::UnconventionalImportAlias,
        Rule::UnsortedDunderSlots,
        Rule::UnusedVariable,
        Rule::UnquotedTypeAlias,
        Rule::UsedDummyVariable,
        Rule::PytestUnittestRaisesAssertion,
        Rule::ForLoopWrites,
        Rule::CustomTypeVarForSelf,
        Rule::PrivateTypeParameter,
        Rule::UnnecessaryAssign,
        Rule::UnnecessaryAssignBeforeYield,
    ]) {
        return;
    }

    let check_unused_exception_target = checker.is_rule_enabled(Rule::UnusedVariable);
    let mut nonlocal_scopes = FxHashMap::default();
    for (binding_id, binding) in checker.semantic.bindings.iter_enumerated() {
        if checker.is_rule_enabled(Rule::UnnecessaryAssign) {
            if binding.kind.is_function_definition() {
                flake8_return::rules::unnecessary_assign(
                    checker,
                    binding.statement(checker.semantic()).unwrap(),
                );
            }
        }
        if checker.is_rule_enabled(Rule::UnnecessaryAssignBeforeYield) {
            if binding.kind.is_function_definition() {
                ruff::rules::unnecessary_assign_before_yield(
                    checker,
                    binding.statement(checker.semantic()).unwrap(),
                );
            }
        }
        if check_unused_exception_target {
            match binding.kind {
                BindingKind::Nonlocal(_, scope) => {
                    nonlocal_scopes.insert((binding.scope, binding.name(checker.source())), scope);
                }
                BindingKind::BoundException => {
                    let nonlocal_scope = if binding.is_nonlocal() {
                        nonlocal_scopes
                            .get(&(binding.scope, binding.name(checker.source())))
                            .copied()
                    } else {
                        None
                    };
                    pyflakes::rules::unused_exception_target(
                        checker,
                        binding_id,
                        binding,
                        nonlocal_scope,
                    );
                }
                _ => {}
            }
        }
        if checker.is_rule_enabled(Rule::InvalidAllFormat) {
            pylint::rules::invalid_all_format(checker, binding);
        }
        if checker.is_rule_enabled(Rule::InvalidAllObject) {
            pylint::rules::invalid_all_object(checker, binding);
        }
        if checker.is_rule_enabled(Rule::NonAsciiName) {
            pylint::rules::non_ascii_name(checker, binding);
        }
        if checker.is_rule_enabled(Rule::UnconventionalImportAlias) {
            flake8_import_conventions::rules::unconventional_import_alias(
                checker,
                binding,
                &checker.settings().flake8_import_conventions.aliases,
            );
        }
        if checker.is_rule_enabled(Rule::UnaliasedCollectionsAbcSetImport) {
            flake8_pyi::rules::unaliased_collections_abc_set_import(checker, binding);
        }
        if !checker.source_type.is_stub() && checker.is_rule_enabled(Rule::UnquotedTypeAlias) {
            flake8_type_checking::rules::unquoted_type_alias(checker, binding);
        }
        if checker.is_rule_enabled(Rule::UnsortedDunderSlots) {
            ruff::rules::sort_dunder_slots(checker, binding);
        }
        if checker.is_rule_enabled(Rule::UsedDummyVariable) {
            ruff::rules::used_dummy_variable(checker, binding, binding_id);
        }
        if checker.is_rule_enabled(Rule::AssignmentInAssert) {
            ruff::rules::assignment_in_assert(checker, binding);
        }
        if checker.is_rule_enabled(Rule::PytestUnittestRaisesAssertion) {
            flake8_pytest_style::rules::unittest_raises_assertion_binding(checker, binding);
        }
        if checker.is_rule_enabled(Rule::ForLoopWrites) {
            refurb::rules::for_loop_writes_binding(checker, binding);
        }
        if checker.is_rule_enabled(Rule::CustomTypeVarForSelf) {
            flake8_pyi::rules::custom_type_var_instead_of_self(checker, binding);
        }
        if checker.is_rule_enabled(Rule::PrivateTypeParameter) {
            pyupgrade::rules::private_type_parameter(checker, binding);
        }
    }
}
