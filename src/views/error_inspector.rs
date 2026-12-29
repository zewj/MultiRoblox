//! One error in full: what happened, the likely cause, the raw code and what to do.

use super::Room;
use crate::backend::Notice;
use crate::components::modal::{Dialog, aside};
use crate::components::{Button, icons, panel};
use crate::error::{ErrorInfo, Recovery};
use crate::redact;
use crate::state::{Page, Ui, recovery_label};
use crate::theme::theme;
use crate::toasts;
use rune::{El, col, icon, row, text};

/// Why it happened, and the code to pass on.
pub fn cause_and_code(error: &ErrorInfo) -> El {
    let t = theme();
    let part = |title: &str, content: El| {
        col()
            .w_full()
            .gap(t.space.xs)
            .child(text(title).font(t.ty.small_label).color(t.c.text_secondary))
            .child(content)
    };
    col()
        .w_full()
        .gap(t.space.md)
        .child(part(
            "Probable cause",
            text(error.cause.as_str())
                .font(t.ty.body)
                .color(t.c.text_primary)
                .wrap(),
        ))
        .child(part(
            "Code",
            panel::copyable("error-code", "code", &error.code),
        ))
}

fn summary(error: &ErrorInfo) -> El {
    let t = theme();
    row()
        .w_full()
        .gap(t.space.sm)
        .items_start()
        .child(
            icon(&icons::ERROR, 16.0)
                .color(t.c.danger)
                .mt(1.0)
                .a11y_hidden(),
        )
        .child(
            text(error.summary.as_str())
                .key("error-summary")
                .font(t.ty.label)
                .color(t.c.text_primary)
                .shrink()
                .wrap_anywhere(),
        )
}

/// Ends up in chats and bug reports, so names and tickets are taken out.
fn as_text(error: &ErrorInfo) -> String {
    let ErrorInfo {
        summary,
        cause,
        code,
        ..
    } = error;
    redact::line(&format!("{summary}\nProbable cause: {cause}\nCode: {code}")).into_owned()
}

pub fn view(s: &Ui, error: &ErrorInfo, room: Room) -> El {
    let details = as_text(error);
    let mut buttons = vec![aside(
        Button::new("Copy details")
            .key("error-copy")
            .quiet()
            .on_press(move |_, tx| toasts::copy("error details", &details, tx)),
    )];
    if error.recovery != Some(Recovery::OpenLogs) {
        buttons.push(Button::new("Open logs").key("error-logs").on_press(|s, _| {
            s.modal = None;
            s.show(Page::Diagnostics);
        }));
    }
    if let Some(recovery) = error.recovery {
        buttons.push(
            Button::new(recovery_label(recovery))
                .key("error-recover")
                .primary()
                .blocked(
                    s.is_settled(recovery)
                        .then_some("This is taken care of already"),
                )
                .on_press(move |s, tx| {
                    s.modal = None;
                    s.recover(recovery, tx);
                }),
        );
    }
    let main = buttons.pop().map(El::autofocus);
    buttons.extend(main);
    let dialog = Dialog {
        key: "error-inspector",
        title: "Error details".into(),
        width: 480.0,
        body: vec![summary(error), cause_and_code(error)],
        buttons,
    }
    .build((room.width, room.height));
    // Its message is away while this is open, so Rune can't find the way back by itself.
    let message = s
        .toasts
        .list()
        .iter()
        .find(|toast| matches!(&toast.notice, Notice::Error(shown) if shown == error));
    match message {
        Some(toast) => dialog.focus_return(format!("toast-{}-details", toast.id)),
        None => dialog,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{WIDE, click, open, press, sent, settle, shows};
    use crate::backend::{Notice, UiCommand};
    use crate::components::modal::tests::words;
    use crate::error::BackendError;
    use crate::scenes;
    use crate::state::Modal;
    use crate::worker::WorkerEnd;
    use rune::{CopyError, Key, Runtime};

    fn failure(recovery: Option<Recovery>) -> ErrorInfo {
        BackendError::ClosedEarly { code: Some(1) }.info(recovery)
    }

    /// The error's message is still there, below its details.
    fn details_of(error: &ErrorInfo) -> (Runtime<Ui>, WorkerEnd) {
        open(WIDE, |s| {
            scenes::instances_populated(s);
            s.toasts.push(Notice::Error(error.clone()), 0.0);
            s.modal = Some(Modal::Error(error.clone()));
        })
    }

    #[test]
    fn it_shows_what_happened_why_and_the_code() {
        let error = failure(None);
        let (rt, _end) = details_of(&error);
        let seen = words(&rt);
        assert!(seen.contains(&error.summary) && seen.contains(&error.cause));
        assert!(seen.contains(&error.code));
        assert!(!shows(&rt, "error-recover"), "nothing can be done about it");
    }

    #[test]
    fn enter_does_what_helps_and_settles_the_message() {
        let (mut rt, end) = details_of(&failure(Some(Recovery::Relaunch(5))));
        press(&mut rt, Key::Enter);
        assert_eq!(sent(&end), [UiCommand::Restart(vec![5])]);
        assert!(rt.state.modal.is_none());
        assert!(rt.state.toasts.list().is_empty());
    }

    #[test]
    fn the_logs_are_one_click_away() {
        for (recovery, button) in [
            (Recovery::Relaunch(5), "error-logs"),
            (Recovery::OpenLogs, "error-recover"),
        ] {
            let (mut rt, end) = details_of(&failure(Some(recovery)));
            click(&mut rt, button);
            assert_eq!(rt.state.page, Page::Diagnostics);
            assert!(rt.state.modal.is_none() && sent(&end).is_empty());
        }
    }

    #[test]
    fn all_of_it_can_be_copied_without_secrets() {
        let error = ErrorInfo {
            cause: r"C:\Users\alex\AppData\Local\Roblox can't be read.".into(),
            ..failure(None)
        };
        let (mut rt, _end) = details_of(&error);
        rt.click("error-copy");
        let copied = rt.take_copy_request().expect("a copy");
        let expected = format!(
            "{}\nProbable cause: {}\nCode: {}",
            error.summary, r"%USERPROFILE%\AppData\Local\Roblox can't be read.", error.code
        );
        assert_eq!(copied.content().text(), expected);
        rt.complete_copy(copied.id().expect("an answer is awaited"), Ok(()));
        settle(&mut rt);
        assert!(words(&rt).contains("Copied the error details"));
    }

    #[test]
    fn a_clipboard_that_is_busy_is_no_silent_failure() {
        let (mut rt, _end) = details_of(&failure(None));
        rt.click("error-code");
        let copied = rt.take_copy_request().expect("a copy");
        let busy = CopyError::Failed("OpenClipboard failed (5)".into());
        rt.complete_copy(copied.id().expect("an answer is awaited"), Err(busy));
        settle(&mut rt);
        assert!(words(&rt).contains("Couldn't copy the code"));
    }
}
