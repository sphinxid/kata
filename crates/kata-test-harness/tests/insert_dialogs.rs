//! Dialogs that put something new into the document.

use kata_ui::commands::WordCommand as C;
use kata_ui::form::FormAction;
use kata_ui::forms::FormKind;
use kata_ui::{AppController, WidgetAction};

fn act(ctrl: &mut AppController, action: WidgetAction) {
    ctrl.dispatch_widget_action(action, 0.0, 0.0);
}

fn on_form(ctrl: &mut AppController, action: FormAction) {
    act(ctrl, WidgetAction::Form(Box::new(action)));
}

fn type_into(ctrl: &mut AppController, key: &'static str, text: &str) {
    ctrl.form.as_mut().expect("open").focus_on(key);
    ctrl.handle_event(kata_ui::UiEvent::TextInput {
        text: text.into(),
        timestamp_ms: 1,
    });
}

#[test]
fn icons_are_found_by_their_name_or_group() {
    let mut ctrl = AppController::new_blank_deterministic();
    act(&mut ctrl, WidgetAction::Word(C::Form(FormKind::Icons)));
    let shown = |ctrl: &AppController| ctrl.form.as_ref()?.chosen_text("icon").map(str::to_string);
    assert!(shown(&ctrl).is_some());
    type_into(&mut ctrl, "search", "transport ship");
    assert_eq!(shown(&ctrl).as_deref(), Some("Ship"));
    on_form(&mut ctrl, FormAction::Ok);
    let floats: Vec<_> = ctrl.doc.floats.values().collect();
    assert_eq!(floats[0].shape().expect("a shape").alt, "Ship icon");

    act(&mut ctrl, WidgetAction::Word(C::Form(FormKind::Icons)));
    type_into(&mut ctrl, "search", "no such thing");
    on_form(&mut ctrl, FormAction::Ok);
    assert!(ctrl.form.is_some(), "tells that there is none");
    assert_eq!(ctrl.doc.floats.len(), 1);
}
