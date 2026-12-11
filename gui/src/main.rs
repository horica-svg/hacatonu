//! LaptopCare desktop window (Tauri). A thin layer over the `laptopcare`
//! library: every check, score and safety rule is the same as in the CLI.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod views;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::Local;
use laptopcare::cleanup::{self, actions, Plan};
use laptopcare::config::{self, Config};
use laptopcare::paths::Allowlist;
use laptopcare::reminder::{self, RemindAction};
use laptopcare::{monitor, rules};

/// A scan result older than this must be repeated before applying it.
const PLAN_MAX_AGE: Duration = Duration::from_secs(15 * 60);

/// The scan the user is looking at. Applying always uses exactly this plan,
/// and only once.
struct Pending {
    plan: Plan,
    allowlist: Allowlist,
    scanned_at: Instant,
}

struct AppState {
    config: Config,
    pending: Arc<Mutex<Option<Pending>>>,
}

/// Runs blocking work off the UI thread.
async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|_| "A apărut o eroare internă. Încearcă din nou.".to_string())?
}

#[tauri::command]
async fn run_check(state: tauri::State<'_, AppState>) -> Result<views::CheckView, String> {
    let config = state.config.clone();
    blocking(move || {
        let diagnostics = monitor::collect_all(config.thresholds.event_window_days);
        let findings = rules::evaluate(&diagnostics, &config.thresholds);
        Ok(views::check_view(&diagnostics, findings))
    })
    .await
}

#[tauri::command]
async fn scan_cleanup(state: tauri::State<'_, AppState>) -> Result<views::CleanupView, String> {
    let config = state.config.clone();
    let pending = state.pending.clone();
    blocking(move || {
        let allowlist = Allowlist::from_environment();
        let plan = cleanup::build_plan(&allowlist, &[], &config.scoring, Local::now());
        let view = views::cleanup_view(&plan);
        *pending.lock().map_err(|_| "Eroare internă.".to_string())? = Some(Pending {
            plan,
            allowlist,
            scanned_at: Instant::now(),
        });
        Ok(view)
    })
    .await
}

/// Moves the safe files of the last scan to the Recycle Bin. The typed
/// confirmation is checked here, not only in the page.
#[tauri::command]
async fn apply_cleanup(
    confirmation: String,
    state: tauri::State<'_, AppState>,
) -> Result<views::ApplyView, String> {
    if !actions::is_confirmed(&confirmation) {
        return Err(format!(
            "Pentru a continua trebuie să scrii {} cu majuscule. Nu am mutat nimic.",
            actions::CONFIRMATION_WORD
        ));
    }
    let pending = state.pending.clone();
    blocking(move || {
        let Some(p) = pending.lock().map_err(|_| "Eroare internă.".to_string())?.take() else {
            return Err("Caută mai întâi fișierele. Nu am mutat nimic.".into());
        };
        if p.scanned_at.elapsed() > PLAN_MAX_AGE {
            return Err(
                "Rezultatele căutării sunt mai vechi de 15 minute. Caută din nou. Nu am mutat nimic."
                    .into(),
            );
        }
        if actions::recycle_bin_limits().disabled {
            return Err(
                "Coșul de reciclare este dezactivat pe acest laptop, deci fișierele ar fi șterse \
                 definitiv. Nu am mutat nimic. Contactează IT."
                    .into(),
            );
        }
        let summary = actions::apply_to_recycle_bin(&p.plan, &p.allowlist)
            .map_err(|e| format!("Nu am putut porni mutarea: {e:#}"))?;
        Ok(views::apply_view(&summary))
    })
    .await
}

#[tauri::command]
async fn restart_status(state: tauri::State<'_, AppState>) -> Result<views::RestartView, String> {
    let thresholds = state.config.thresholds.clone();
    blocking(move || {
        let d = reminder::current_diagnostics();
        let needed = rules::restart_recommended(&d, &thresholds);
        Ok(views::restart_view(
            d.system.uptime_seconds,
            d.reboot.pending,
            needed,
        ))
    })
    .await
}

#[tauri::command]
async fn snooze_reminder(state: tauri::State<'_, AppState>) -> Result<String, String> {
    let config = state.config.clone();
    blocking(move || reminder::run(&config, RemindAction::Snooze).map_err(|e| format!("{e:#}")))
        .await
}

fn main() {
    // config.toml next to the executable; invalid or missing -> defaults.
    let config = config::load(None).map(|(c, _)| c).unwrap_or_default();
    tauri::Builder::default()
        .manage(AppState {
            config,
            pending: Arc::new(Mutex::new(None)),
        })
        .invoke_handler(tauri::generate_handler![
            run_check,
            scan_cleanup,
            apply_cleanup,
            restart_status,
            snooze_reminder
        ])
        .run(tauri::generate_context!())
        .expect("LaptopCare nu a putut porni fereastra");
}
