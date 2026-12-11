//! Headless checks that a text field paints its text - and the underline an
//! input method draws under a pre-edit - inside its own bounds, at every
//! display scale factor.
//!
//! `gpui-kit`'s single-line `Input` renders at a fixed `Size::Medium` (32px).
//! Its inherent `h()` / `h_full()` methods are for multi-line fields and shadow
//! [`Styled::h()`], so `.h(px(..))` on a single-line field is silently ignored.
//! The 32px box also leaves a content box shorter than the kit's 20px line box,
//! so a field that asks for 20px text loses the bottom of its glyphs and the
//! pre-edit underline with them.
//!
//! The pages now size these fields through `components::form_input`, which asks
//! the kit for `Size::Large` and keeps the 20px face. These tests render the
//! same construction the pages use, type a pre-edit into each field, and check
//! the painted underline against the field's bounds at 100%, 125%, 150% and
//! 200% scaling.

use gpui_kit::base::Root;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::test::{TestInput, TestWindowExt};
use gpui_kit::{
    AppContext as _, Context, ElementInputHandler, Entity, IntoElement, ParentElement, Render,
    Styled as _, TestAppContext, VisualTestContext, Window, div, px, size,
};

use crate::ui::components;

/// How a page builds the field.
#[derive(Clone, Copy, Debug)]
enum Kind {
    /// The kit's default field, used where the text is the kit's own size.
    Default,
    /// A form field built by [`components::form_input`].
    Form,
}

impl Kind {
    fn build(self, state: &Entity<InputState>) -> Input {
        match self {
            Self::Default => Input::new(state),
            Self::Form => components::form_input(state),
        }
    }

    /// The height the kit should lay this kind out at, in logical pixels.
    fn height(self) -> f32 {
        match self {
            Self::Default => 32.0,
            Self::Form => 44.0,
        }
    }
}

struct Field {
    label: &'static str,
    kind: Kind,
}

/// The fields the pages draw, with the construction each page uses.
const FIELDS: [Field; 4] = [
    Field {
        label: "colour hex box, components.rs:color_setting",
        kind: Kind::Default,
    },
    Field {
        label: "font search, pages/font.rs",
        kind: Kind::Default,
    },
    Field {
        label: "export paths, pages/export.rs",
        kind: Kind::Form,
    },
    Field {
        label: "monitor path, pages/monitor.rs",
        kind: Kind::Form,
    },
];

/// The scale factors a Windows display is commonly set to.
const SCALES: [f32; 4] = [1.0, 1.25, 1.5, 2.0];

/// Half a device pixel of slack: layout snaps to whole device pixels.
const SLACK: f32 = 0.5;

struct Harness {
    state: Entity<InputState>,
    kind: Kind,
}

impl Render for Harness {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().p(px(24.)).child(
            div()
                .w(px(320.))
                .child(self.kind.build(&self.state).id("field")),
        )
    }
}

/// What one rendered field looked like.
struct Measured {
    /// The height the field rendered at, in logical pixels.
    height: f32,
    underlines: usize,
    /// How far the lowest underline reaches past the field's bottom edge.
    /// Negative means the underline keeps that much clearance.
    overhang: f32,
    /// Whether a clip cut the underline short.
    clipped: bool,
}

fn measure(cx: &mut TestAppContext, field: &Field, scale: f32) -> Measured {
    let mut built = None;
    let window = cx.open_window(size(px(420.), px(160.)), |window, cx| {
        let state = cx.new(|cx| InputState::new(window, cx));
        built = Some(state.clone());
        let content = cx.new(|_| Harness {
            state,
            kind: field.kind,
        });
        Root::new(content, window, cx)
    });
    let state = built.expect("the window ran its builder");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.run_until_parked();
    cx.simulate_scale_factor_change(scale);
    cx.update(|window, cx| window.draw(cx).clear(cx));

    // Type a pre-edit: an input method marks the text it has not committed yet,
    // and the input underlines the marked run. It only marks text in the field
    // that has the keyboard, so click first.
    cx.update(|window, cx| {
        window.click("field", cx);
        let bounds = window.find("field").bounds();
        let mut input = TestInput::new(ElementInputHandler::new(bounds, state.clone()), window);
        input.compose_text(None, "中", Some(1..1), cx);
    });

    let scale = cx.update(|window, _| window.scale_factor());
    let field_bounds = cx.update(|window, _| window.find("field").bounds().scale(scale));
    let underlines = cx.update(|window, _| window.painted_underlines());

    let mut overhang = f32::MIN;
    let mut clipped = false;
    for underline in &underlines {
        overhang =
            overhang.max(underline.bounds.bottom().as_f32() - field_bounds.bottom().as_f32());
        let shown = underline.bounds.intersect(&underline.content_mask.bounds);
        if underline.bounds.size.height.as_f32() - shown.size.height.as_f32() > SLACK {
            clipped = true;
        }
    }

    Measured {
        height: field_bounds.size.height.as_f32() / scale,
        underlines: underlines.len(),
        // No underline at all is reported as no overhang; the caller checks the
        // count separately so a silent failure cannot pass as a clean one.
        overhang: if overhang == f32::MIN { 0.0 } else { overhang },
        clipped,
    }
}

/// Every field must lay out at the size its construction asks for, and paint
/// its pre-edit underline inside its own bounds at every display scale.
#[gpui_kit::test]
fn a_field_paints_its_underline_inside_its_bounds(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);

    let mut rows = Vec::new();
    let mut failures = Vec::new();
    for field in &FIELDS {
        for scale in SCALES {
            let measured = measure(cx, field, scale);
            if (measured.height - field.kind.height()).abs() > SLACK {
                failures.push(format!(
                    "{} at {scale}x: expected a {:.0}px field, rendered {:.2}px",
                    field.label,
                    field.kind.height(),
                    measured.height
                ));
            }
            if measured.underlines == 0 {
                failures.push(format!(
                    "{} at {scale}x: the pre-edit painted no underline at all",
                    field.label
                ));
            }
            if measured.overhang > SLACK {
                failures.push(format!(
                    "{} at {scale}x: the underline reaches {:.2}px past the field",
                    field.label, measured.overhang
                ));
            }
            if measured.clipped {
                failures.push(format!(
                    "{} at {scale}x: the underline is clipped by the field",
                    field.label
                ));
            }
            rows.push(format!(
                "  {:<44} {:>4}x  height {:>6.2}px  underlines {}  overhang {:+.2}px{}",
                field.label,
                scale,
                measured.height,
                measured.underlines,
                measured.overhang,
                if measured.clipped { "  clipped" } else { "" }
            ));
        }
    }

    println!("field underline measurements:\n{}", rows.join("\n"));
    assert!(
        failures.is_empty(),
        "text fields do not paint their underline inside themselves:\n{}\n\nmeasurements:\n{}",
        failures.join("\n"),
        rows.join("\n")
    );
}
