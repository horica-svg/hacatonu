//! Rules engine against recorded-style diagnostics (tests/fixtures/*.json).

use laptopcare::config::Thresholds;
use laptopcare::monitor::Diagnostics;
use laptopcare::report::{render_check, CheckReport};
use laptopcare::rules::{evaluate, overall, Finding, Severity};

fn load(name: &str) -> Diagnostics {
    let path = format!("{}/tests/fixtures/{name}.json", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).unwrap();
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn severity_of(findings: &[Finding], id: &str) -> Option<Severity> {
    findings.iter().find(|f| f.id == id).map(|f| f.severity)
}

#[test]
fn healthy_fixture_has_only_ok_findings() {
    let findings = evaluate(&load("healthy"), &Thresholds::default());
    assert_eq!(overall(&findings), Severity::Ok, "{findings:#?}");
    for id in [
        "ram",
        "disk:C:\\",
        "reboot",
        "startup",
        "storage:0",
        "battery",
        "bsod",
        "temperature",
    ] {
        assert_eq!(severity_of(&findings, id), Some(Severity::Ok), "{id}");
    }
}

#[test]
fn struggling_fixture_triggers_every_rule() {
    let d = load("struggling");
    let findings = evaluate(&d, &Thresholds::default());
    assert_eq!(severity_of(&findings, "ram"), Some(Severity::Warning)); // 91 %
    assert_eq!(
        severity_of(&findings, "disk:C:\\"),
        Some(Severity::Critical)
    ); // 4 %
    assert_eq!(severity_of(&findings, "disk:D:\\"), Some(Severity::Warning)); // 8 %
    assert_eq!(severity_of(&findings, "disk:E:\\"), None); // removable
    assert_eq!(severity_of(&findings, "reboot"), Some(Severity::Warning)); // 22 days + pending
    assert_eq!(severity_of(&findings, "startup"), Some(Severity::Info)); // 6 enabled
    assert_eq!(
        severity_of(&findings, "storage:0"),
        Some(Severity::Critical)
    );
    assert_eq!(severity_of(&findings, "battery"), Some(Severity::Info)); // 47 % wear
    assert_eq!(severity_of(&findings, "bsod"), Some(Severity::Critical)); // 4 in 30 days
    assert_eq!(severity_of(&findings, "shutdowns"), Some(Severity::Warning)); // 6
    assert_eq!(
        severity_of(&findings, "hardware_errors"),
        Some(Severity::Warning)
    );
    assert_eq!(
        severity_of(&findings, "disk_errors"),
        Some(Severity::Warning)
    );
    assert_eq!(severity_of(&findings, "throttling"), Some(Severity::Info));
    assert_eq!(
        severity_of(&findings, "temperature"),
        Some(Severity::Warning)
    ); // 97 °C, limiting
    assert_eq!(overall(&findings), Severity::Critical);

    let ram = findings.iter().find(|f| f.id == "ram").unwrap();
    assert!(
        ram.explanation.contains("chrome.exe"),
        "names the top consumer"
    );
    let bsod = findings.iter().find(|f| f.id == "bsod").unwrap();
    assert!(bsod.explanation.contains("0x0000009f") && bsod.explanation.contains("09.12.2026"));
    let startup = findings.iter().find(|f| f.id == "startup").unwrap();
    assert!(startup.explanation.contains("Discord"));
    assert!(
        !startup.explanation.contains("Steam"),
        "disabled items are not listed"
    );

    // Every non-OK finding tells the user what to do, never to shut down.
    for f in findings.iter().filter(|f| f.severity != Severity::Ok) {
        assert!(!f.action.is_empty(), "{} has no action", f.id);
        let text = format!("{} {} {}", f.title, f.explanation, f.action).to_lowercase();
        assert!(!text.contains("oprește"), "{}: {text}", f.id);
    }
    // Most severe first.
    assert!(findings.windows(2).all(|w| w[0].severity >= w[1].severity));
}

#[test]
fn custom_thresholds_change_the_outcome() {
    let d = load("struggling");
    let t = Thresholds {
        ram_warning_percent: 95.0,
        startup_items_info_count: 10,
        battery_wear_info_percent: 50.0,
        ..Thresholds::default()
    };
    let findings = evaluate(&d, &t);
    assert_eq!(severity_of(&findings, "ram"), Some(Severity::Ok));
    assert_eq!(severity_of(&findings, "startup"), Some(Severity::Ok));
    assert_eq!(severity_of(&findings, "battery"), Some(Severity::Ok));
}

#[test]
fn one_unexpected_shutdown_is_not_reported() {
    // The healthy fixture has 1 unexpected shutdown, below the default of 3.
    let findings = evaluate(&load("healthy"), &Thresholds::default());
    assert_eq!(severity_of(&findings, "shutdowns"), None);
}

#[test]
fn unknown_fixture_does_not_crash_and_reports_unknown() {
    let d = load("unknown");
    let findings = evaluate(&d, &Thresholds::default());
    assert!(findings.iter().all(|f| f.severity == Severity::Ok));
    let text = render_check(&d, &findings);
    assert!(text.contains("necunoscut"));
}

#[test]
fn json_report_round_trips_the_diagnostics() {
    let d = load("struggling");
    let findings = evaluate(&d, &Thresholds::default());
    let json = serde_json::to_value(CheckReport::new(&d, &findings)).unwrap();
    assert_eq!(json["overall"], "critical");
    let back: Diagnostics = serde_json::from_value(json["diagnostics"].clone()).unwrap();
    assert_eq!(back, d);
}
