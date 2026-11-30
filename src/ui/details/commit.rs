//! Details of the selected commit, in three blocks: the message (with Copy SHA / Edit message),
//! who and when (author, committer, SHA, parents), then the changed files.
//! When several commits are picked (Ctrl/Shift+click), `show_multi` lists them and offers Squash.

use crate::app::{Action, RepoTab, Selection};
use crate::avatars::Avatars;
use crate::git::{CommitDetails, DiffSource, RepoState};
use crate::ui::icons::Icon;
use crate::ui::menus;
use crate::ui::paint::text_fit;
use crate::ui::theme::{self, *};
use crate::ui::widgets::{avatar, file_row, panel_header, primary_button, secondary_button};
use eframe::egui::{
    self, pos2, vec2, CornerRadius, Frame, Margin, Rect, RichText, Sense, Stroke, Ui,
};

/// Width of the labels column in the details card.
const LABEL_W: f32 = 92.0;

pub fn show(ui: &mut Ui, tab: &mut RepoTab, avatars: &Avatars, acts: &mut Vec<Action>) {
    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
    if tab.multi() {
        show_multi(ui, tab, acts);
        return;
    }
    panel_header(ui, "COMMIT", CYAN);
    let Some(c) = tab.details.clone() else {
        ui.add_space(20.0);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new(tr!("commit.unavailable")).color(TEXT_FAINT))
        });
        return;
    };
    let selected_path = tab.diff.as_ref().map(|(f, _)| f.path.clone());
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            Frame::new()
                .inner_margin(Margin {
                    left: 16,
                    right: 16,
                    top: 14,
                    bottom: 4,
                })
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 8.0);
                    message_block(ui, tab, &c, acts);
                    ui.add_space(6.0);
                    section_title(ui, tr!("commit.section.details"));
                    details_card(ui, tab, &c, avatars, acts);
                    ui.add_space(6.0);
                    section_title(ui, tr!("commit.section.changes"));
                    changes_summary(ui, &c);
                });
            let parent = c.parents.first().cloned();
            if c.files.is_empty() {
                ui.add_space(8.0);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new(tr!("commit.no_files")).color(TEXT_FAINT))
                });
            }
            for f in &c.files {
                let sel = selected_path.as_deref() == Some(f.path.as_str());
                let (resp, _) = file_row(ui, f, sel, &[]);
                menus::file_menu(&resp, tab, &f.path, acts);
                let resp = match &f.orig_path {
                    Some(o) => resp.on_hover_text(format!("{o} -> {}", f.path)),
                    None => resp,
                };
                if resp.clicked() {
                    acts.push(Action::OpenDiff(
                        DiffSource::Commit {
                            hash: c.hash.clone(),
                            parent: parent.clone(),
                        },
                        f.path.clone(),
                    ));
                }
            }
            ui.add_space(16.0);
        });
}

/// A small uppercase title above a block.
fn section_title(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .font(theme::semibold(10.5))
            .color(TEXT_FAINT),
    );
}

/// The subject, the rest of the message in a soft box, and the actions on the commit.
fn message_block(ui: &mut Ui, tab: &RepoTab, c: &CommitDetails, acts: &mut Vec<Action>) {
    let (subject, rest) = match c.message.split_once('\n') {
        Some((s, r)) => (s.trim().to_string(), r.trim().to_string()),
        None => (c.message.trim().to_string(), String::new()),
    };
    ui.add(
        egui::Label::new(
            RichText::new(subject)
                .font(theme::semibold(17.0))
                .color(TEXT),
        )
        .wrap(),
    );
    if !rest.is_empty() {
        Frame::new()
            .fill(BG2)
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(12, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(
                    egui::Label::new(
                        RichText::new(rest)
                            .font(theme::regular(13.0))
                            .color(TEXT_DIM),
                    )
                    .wrap(),
                );
            });
    }
    ui.horizontal_wrapped(|ui| {
        if secondary_button(ui, tr!("commit.copy_sha_button"), Some(Icon::Copy), CYAN)
            .on_hover_text(&c.hash)
            .clicked()
        {
            acts.push(Action::Copy(c.hash.clone()));
        }
        let can_edit = tab.is_head_ancestor(&c.hash)
            && tab.data.as_ref().map(|d| d.state) == Some(RepoState::Clean);
        if can_edit
            && secondary_button(ui, tr!("commit.edit_message"), Some(Icon::Commit), VIOLET)
                .on_hover_text(tr!("commit.edit_message_hint"))
                .clicked()
        {
            acts.push(Action::EditCommit(c.hash.clone()));
        }
    });
}

/// One "label   value" line of the details card.
fn row(ui: &mut Ui, label: &str, value: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(LABEL_W, 20.0), Sense::hover());
        ui.painter().text(
            pos2(r.left(), r.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            theme::regular(12.0),
            TEXT_FAINT,
        );
        value(ui);
    });
}

/// Author (picture, name, e-mail), date, committer when different, SHA and parents.
fn details_card(
    ui: &mut Ui,
    tab: &RepoTab,
    c: &CommitDetails,
    avatars: &Avatars,
    acts: &mut Vec<Action>,
) {
    Frame::new()
        .fill(BG2)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = vec2(6.0, 7.0);
            // Author: picture, name and e-mail.
            let (rect, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
            let p = ui.painter();
            let github = tab
                .data
                .as_ref()
                .and_then(|d| crate::avatars::github_repo(d));
            let picture = avatars.get(&c.email, &tab.path, github.as_deref());
            avatar(
                p,
                pos2(rect.left() + 18.0, rect.center().y),
                18.0,
                &c.author,
                picture.as_ref(),
            );
            text_fit(
                p,
                rect.left() + 46.0,
                rect.center().y - 9.0,
                &c.author,
                theme::semibold(14.0),
                TEXT,
                rect.width() - 50.0,
            );
            text_fit(
                p,
                rect.left() + 46.0,
                rect.center().y + 10.0,
                &c.email,
                theme::regular(11.5),
                TEXT_FAINT,
                rect.width() - 50.0,
            );
            let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
            ui.painter().rect_filled(line, 0.0, BORDER);

            row(ui, tr!("commit.date"), |ui| {
                ui.label(RichText::new(&c.author_date).color(TEXT_DIM));
            });
            if c.committer != c.author || c.commit_date != c.author_date {
                row(ui, tr!("commit.committer"), |ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("{} - {}", c.committer, c.commit_date))
                                .color(TEXT_DIM),
                        )
                        .wrap(),
                    );
                });
            }
            row(ui, "SHA", |ui| {
                let b = ui.add(
                    egui::Button::new(
                        RichText::new(&c.hash[..10.min(c.hash.len())])
                            .font(theme::mono(12.5))
                            .color(CYAN),
                    )
                    .fill(alpha(CYAN, 0.08))
                    .stroke(Stroke::new(1.0, alpha(CYAN, 0.35))),
                );
                if b.on_hover_text(tr!("commit.copy_sha")).clicked() {
                    acts.push(Action::Copy(c.hash.clone()));
                }
            });
            if !c.parents.is_empty() {
                let label = if c.parents.len() > 1 {
                    tr!("commit.parents_label")
                } else {
                    tr!("commit.parent_label")
                };
                row(ui, label, |ui| {
                    for p in &c.parents {
                        let b = ui.add(
                            egui::Button::new(
                                RichText::new(&p[..7.min(p.len())])
                                    .font(theme::mono(12.0))
                                    .color(TEXT_DIM),
                            )
                            .fill(BG3),
                        );
                        if b.on_hover_text(tr!("commit.go_to_parent")).clicked() {
                            acts.push(Action::Reveal(p.clone()));
                        }
                    }
                });
            }
        });
}

/// "3 files  +40 -12" and a bar showing the share of added and removed lines.
fn changes_summary(ui: &mut Ui, c: &CommitDetails) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(if c.files.len() == 1 {
                tr!("commit.files_one", n = c.files.len())
            } else {
                tr!("commit.files_other", n = c.files.len())
            })
            .font(theme::semibold(13.0))
            .color(TEXT),
        );
        ui.label(
            RichText::new(format!("+{}", c.additions))
                .font(theme::semibold(12.5))
                .color(ADDED),
        );
        ui.label(
            RichText::new(format!("-{}", c.deletions))
                .font(theme::semibold(12.5))
                .color(REMOVED),
        );
    });
    let total = (c.additions + c.deletions) as f32;
    if total > 0.0 {
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
        let p = ui.painter();
        p.rect_filled(bar, CornerRadius::same(3), BG3);
        let split = bar.left() + bar.width() * c.additions as f32 / total;
        p.rect_filled(
            Rect::from_min_max(bar.min, pos2(split, bar.bottom())),
            CornerRadius::same(3),
            ADDED,
        );
        p.rect_filled(
            Rect::from_min_max(pos2(split, bar.top()), bar.max),
            CornerRadius::same(3),
            REMOVED,
        );
    }
}

/// Several commits picked: how many, Squash, and the list.
fn show_multi(ui: &mut Ui, tab: &RepoTab, acts: &mut Vec<Action>) {
    panel_header(ui, "COMMITS", VIOLET);
    let Some(d) = tab.data.as_ref() else { return };
    let run = tab.squash_run();
    let clean = d.state == RepoState::Clean;
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            Frame::new()
                .inner_margin(Margin::symmetric(16, 14))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 8.0);
                    ui.label(
                        RichText::new(tr!("multi.title", n = tab.picked.len()))
                            .font(theme::semibold(17.0))
                            .color(TEXT),
                    );
                    ui.add(
                        egui::Label::new(RichText::new(tr!("multi.hint")).color(TEXT_FAINT)).wrap(),
                    );
                    ui.add_space(4.0);
                    let ok = run.is_ok() && clean;
                    let w = ui.available_width();
                    if primary_button(ui, tr!("multi.squash"), ok, w, 38.0).clicked() {
                        acts.push(Action::Squash);
                    }
                    let why = match (&run, clean) {
                        (Err(why), _) => Some(*why),
                        (Ok(_), false) => Some(tr!("action.edit_commit_busy_text")),
                        _ => None,
                    };
                    if let Some(why) = why {
                        ui.add(egui::Label::new(RichText::new(why).color(WARNING)).wrap());
                    } else {
                        ui.add(
                            egui::Label::new(
                                RichText::new(tr!("multi.squash_hint")).color(TEXT_FAINT),
                            )
                            .wrap(),
                        );
                    }
                    if secondary_button(ui, tr!("multi.clear"), Some(Icon::Close), TEXT_DIM)
                        .clicked()
                    {
                        let keep = match &tab.selection {
                            Selection::Commit(h) => Selection::Commit(h.clone()),
                            _ => Selection::None,
                        };
                        acts.push(Action::Select(keep));
                    }
                    ui.add_space(6.0);
                    // The picked commits, in graph order (newest first).
                    for c in d.commits.iter().filter(|c| tab.picked.contains(&c.hash)) {
                        let (rect, resp) = ui
                            .allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
                        let p = ui.painter();
                        p.rect_filled(
                            rect,
                            CornerRadius::same(10),
                            if resp.hovered() { BG3 } else { BG2 },
                        );
                        let sw = text_fit(
                            p,
                            rect.left() + 10.0,
                            rect.top() + 13.0,
                            c.short(),
                            theme::mono(12.0),
                            CYAN,
                            70.0,
                        );
                        text_fit(
                            p,
                            rect.left() + 18.0 + sw,
                            rect.top() + 13.0,
                            &c.subject,
                            theme::regular(13.0),
                            TEXT,
                            rect.width() - sw - 28.0,
                        );
                        text_fit(
                            p,
                            rect.left() + 10.0,
                            rect.top() + 29.0,
                            &format!("{} - {}", c.author, c.date),
                            theme::regular(11.5),
                            TEXT_FAINT,
                            rect.width() - 20.0,
                        );
                        if resp.clicked() {
                            acts.push(Action::Reveal(c.hash.clone()));
                        }
                    }
                });
        });
}
