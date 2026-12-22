use super::*;
use crate::{para, row, sub, text, tr, ComboBox, Icon, Ui, Weight, MUTED, WHITE};

pub(crate) fn settings(ui: &mut Ui) {
    crate::heading(ui, tr("Global shortcuts"));
    if !cfg!(windows) {
        para(
            ui,
            tr("Global shortcuts are not available on this platform."),
        );
        return;
    }
    para(
        ui,
        tr("Only shortcuts you assign are reserved, even while Rustify is in the background."),
    );
    let snapshot = *shared();
    if snapshot.load_failed {
        para(
            ui,
            tr("Could not load global shortcuts. Nothing was registered."),
        );
    }
    if snapshot.save_failed {
        para(
            ui,
            tr("Could not save global shortcuts. Previous assignments were kept."),
        );
    }
    let mut config = snapshot.config;
    let keys: Vec<_> = std::iter::once(tr("Off"))
        .chain(KEYS.iter().map(|(_, label)| *label))
        .collect();
    for (i, action) in Action::ALL.into_iter().enumerate() {
        let mut assigned = config.bindings[i];
        let mut modifiers = assigned.map(|b| b.modifiers.label_index()).unwrap_or(0);
        let mut key = assigned
            .and_then(|b| KEYS.iter().position(|k| k.0 == b.vk).map(|j| j + 1))
            .unwrap_or(0);
        let a = row(ui, 28.);
        text(ui, a, tr(action.label()), 14., Weight::Semibold, WHITE);
        let detail = row(ui, 40.);
        let mod_width = (detail.width() * 0.35).min(155.);
        let key_width = (detail.width() * 0.18).min(90.);
        let combo = sub(detail, 0., 0., mod_width, 34.);
        let k = sub(detail, mod_width + 6., 0., key_width, 34.);
        let before_mod = ui.ctx.access_nodes().len();
        let picked_mod = ui.add_enabled(assigned.is_some(), |ui| {
            ui.in_rect(("hotkey-mod", i), combo, |ui| {
                ComboBox::new(&mut modifiers, &Modifiers::LABELS)
                    .width(combo.width())
                    .show(ui)
            })
        });
        ui.ctx.access_label_since(
            before_mod,
            &format!("{}: {}", tr(action.label()), tr("Shortcut modifiers")),
        );
        let before_key = ui.ctx.access_nodes().len();
        let picked_key = ui.in_rect(("hotkey-key", i), k, |ui| {
            ComboBox::new(&mut key, &keys)
                .width(k.width())
                .max_height(220.)
                .show(ui)
        });
        ui.ctx.access_label_since(
            before_key,
            &format!("{}: {}", tr(action.label()), tr("Shortcut key")),
        );
        if picked_mod || picked_key {
            assigned = key
                .checked_sub(1)
                .and_then(|index| KEYS.get(index))
                .map(|(vk, _)| Binding {
                    modifiers: Modifiers::ALL[modifiers],
                    vk: *vk,
                });
            config.bindings[i] = assigned;
        }
        let status_row = row(ui, 19.);
        text(
            ui,
            status_row,
            tr(snapshot.status[i].label()),
            12.,
            Weight::Regular,
            MUTED,
        );
    }
    let clear = (snapshot.load_failed || config.bindings.iter().any(Option::is_some))
        && crate::action(ui, tr("Clear global shortcuts"), Icon::Close, false);
    if clear {
        config = Config::default();
    }
    if config != snapshot.config || clear {
        persist(config);
        ui.ctx.request_repaint();
    }
    let failed = snapshot
        .status
        .iter()
        .any(|s| matches!(s, Status::Conflict | Status::Unavailable));
    if failed && crate::action(ui, tr("Retry shortcut registration"), Icon::Repeat, false) {
        let mut state = shared();
        state.revision = state.revision.wrapping_add(1);
        state.status = assigned_statuses(state.config, Status::Waiting);
        ui.ctx.request_repaint();
    }
}
