//! Frozen scenarios separate from the bodies under review.
use super::*;
use semaprax::assurance_manifest::{
    generate, obligation_id, AssuranceClass as Class, AssuranceManifestOptions,
    ObligationKind as Kind,
};
use semaprax::requirement_traceability::{
    evaluate_requirement, EvidenceInput, Requirement, RequirementCriterion,
};
use serde_json::Value;

const MONEY: &str = include_str!("../../../examples/law-packs/money-state.spx");
const WEAK: &str = include_str!(
    "../../../benchmarks/cross-language-v1/contract_review/fixtures/conservation_only.spx"
);

fn trace(path: &Path, id: &str, owner: &str, clauses: &[(Kind, String, Class)]) -> String {
    let source = path.to_str().unwrap();
    let mut requirement =
        Requirement::new(id, "Frozen clause coverage for independent scenarios").unwrap();
    for (kind, locator, minimum) in clauses {
        let criterion =
            RequirementCriterion::new(source, obligation_id(*kind, owner, locator), *minimum)
                .unwrap();
        requirement = requirement.with_criterion(criterion).unwrap();
    }
    let envelope = generate(path, &AssuranceManifestOptions::default()).unwrap();
    let inputs = [EvidenceInput {
        source_path: source,
        envelope: &envelope,
    }];
    let first = evaluate_requirement(&requirement, &inputs).unwrap();
    assert_eq!(first, evaluate_requirement(&requirement, &inputs).unwrap());
    let result: Value = serde_json::from_str(&first).unwrap();
    assert_eq!(result["satisfaction"], "satisfied", "{result}");
    assert_eq!(result["criteria"].as_array().unwrap().len(), clauses.len());
    first
}

#[test]
fn retry_bank_holds_protocol_fixed_and_replays_every_state_event_pair() {
    // All six states × eight events. Each unspecified pair must return -1.
    let permitted = [
        (0, 0, 3),
        (1, 1, 4),
        (1, 2, 6),
        (3, 3, 0),
        (3, 4, 10),
        (3, 5, 8),
        (0, 6, 8),
        (1, 7, 8),
    ];
    let cases = [
        ("reference", SOURCE.to_owned(), None),
        (
            "lost_request_identity",
            MUTANT.to_owned(),
            Some((3, 4, 10, 0)),
        ),
        (
            "omitted_failure",
            SOURCE.replace("event == 2 { 6 }", "event == 2 { -1 }"),
            Some((1, 2, 6, -1)),
        ),
        (
            "constant_success",
            SOURCE.replace("event == 2 { 6 }", "event == 2 { 4 }"),
            Some((1, 2, 6, 4)),
        ),
        (
            "wrong_boundary",
            SOURCE.replace("request_id(event) == 101", "request_id(event) < 101"),
            Some((3, 3, 0, 10)),
        ),
    ];
    let prefix = SOURCE.split_once("fn dispatch").unwrap().0;
    for (name, body, expected) in cases {
        assert!(body.starts_with(prefix));
        let candidate = fixture(&body);
        let path = candidate.0.path().join("src/machine.spx");
        trace(
            &path,
            "payment.retry.active-101",
            "payment.protocol",
            &[(
                Kind::SessionProtocol,
                "protocol:static-validation".into(),
                Class::CompilerProved,
            )],
        );
        let mut found = Vec::new();
        for state in 0..6 {
            for event in 0..8 {
                let allowed = permitted
                    .iter()
                    .find(|&&(s, e, _)| (s, e) == (state, event))
                    .map_or(-1, |x| x.2);
                let actual = evaluate(&candidate, state, event);
                if actual != allowed {
                    found.push((state, event, allowed, actual));
                }
            }
        }
        assert_eq!(found, expected.into_iter().collect::<Vec<_>>(), "{name}");
        let result = with_authenticated_project(&candidate.manifest(), |snapshot| {
            check_project_source_protocol(
                &snapshot.retain_revision(),
                "payment.protocol",
                "payment.dispatch",
                "payment.step",
                "Succeeded",
                "charge",
                BOUNDS,
            )
            .map_err(|e| vec![e])
        });
        if expected.is_some() {
            assert_eq!(result.unwrap_err()[0].code, "SPX-LP406", "{name}");
        } else {
            assert!(result.unwrap().model_checked());
        }
        assert_eq!(std::fs::read_to_string(path).unwrap(), body);
    }
}

#[test]
fn exact_amount_bank_links_the_same_debit_scenario_to_current_guards() {
    const ORIGINAL: &str = "Accounts { debit: Account { balance: before.debit.balance - amount }, credit: Account { balance: before.credit.balance + amount } }";
    const DRIVER: &str = r#"fn main() -> i64 {
    let start = Accounts { debit: Account { balance: 4 }, credit: Account { balance: 1 } };
    let after = transfer(start, 3);
    after.debit.balance * 10 + after.credit.balance
}"#;
    let swapped = ORIGINAL
        .replace(" - amount", " + amount")
        .replace("credit.balance + amount", "credit.balance - amount");
    let equivalent = ORIGINAL.replace(
        "before.credit.balance + amount",
        "amount + before.credit.balance",
    );
    let cases = [
        (WEAK, "before", Some("41")), // conserves five, fails the independent debit
        (MONEY, ORIGINAL, Some("14")),
        (MONEY, equivalent.as_str(), Some("14")),
        (MONEY, "before", None),
        (MONEY, swapped.as_str(), None),
    ];
    for (source, body, expected) in cases {
        let temp = crate::temp_dir::TempDir::new("opt-money-candidate");
        let file = temp.path().join("money.spx");
        let (prefix, _) = source.split_once("fn main()").unwrap();
        assert_eq!(prefix.matches(ORIGINAL).count(), 1);
        let candidate = format!("{}{DRIVER}\n", prefix.replace(ORIGINAL, body));
        let program = semaprax::parse(&candidate, &file).unwrap();
        let canonical = semaprax::format::canonical(&program);
        std::fs::write(&file, &canonical).unwrap();
        let weak = source == WEAK;
        let req: Value = serde_json::from_str(if weak {
            include_str!("../../../benchmarks/cross-language-v1/contract_review/fixtures/transfer_conservation.json")
        } else {
            include_str!("../../../benchmarks/cross-language-v1/contract_review/fixtures/transfer_exact.json")
        }).unwrap();
        assert_eq!(req["function"], "law07.transfer");
        assert_eq!(
            req["approved_domain"],
            serde_json::json!({
                "before.debit.balance":[0,4], "before.credit.balance":[0,4], "amount":[0,4]
            })
        );
        let scenarios = &req["scenarios"];
        assert_eq!(
            scenarios[0]["input"],
            serde_json::json!({"before":{"debit":{"balance":4},"credit":{"balance":1}},"amount":3})
        );
        assert_eq!(
            scenarios[0]["result"],
            serde_json::json!({"debit":{"balance":1},"credit":{"balance":4}})
        );
        assert_eq!(scenarios[1]["result"], scenarios[0]["input"]["before"]);
        assert_eq!(scenarios[2]["kind"], "excluded_input");
        let clauses: Vec<_> = req["protected_clauses"]
            .as_array()
            .unwrap()
            .iter()
            .map(|clause| {
                let (role, n) = clause.as_str().unwrap().split_once('.').unwrap();
                let (kind, locator) = match role {
                    "requires" => (Kind::Precondition, "require"),
                    "ensures" => (Kind::Postcondition, "ensure"),
                    _ => panic!("unsupported requirement slot"),
                };
                (kind, format!("{locator}:{n}"), Class::RuntimeGuarded)
            })
            .collect();
        assert_eq!(clauses.len(), if weak { 7 } else { 9 });
        trace(
            &file,
            req["requirement_id"].as_str().unwrap(),
            req["function"].as_str().unwrap(),
            &clauses,
        );
        let result =
            interpreter::interpret(&file, "law07.main", &[], &InterpreterOptions::default())
                .unwrap();
        interpreter::verify_envelope(&result.envelope).unwrap();
        let report: Value = serde_json::from_str(&result.envelope).unwrap();
        let out = &report["payload"]["outcome"];
        assert_eq!(result.returned, expected.is_some(), "{out}");
        if let Some(value) = expected {
            assert_eq!(out["value"], value);
        } else {
            assert_eq!(out["status"]["domain_id"], "semaprax.contract.v1");
            assert_eq!(out["status"]["code"], 2);
        }
        assert_eq!(std::fs::read_to_string(&file).unwrap(), canonical);
    }
}
