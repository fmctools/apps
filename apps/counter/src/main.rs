
#![cfg_attr(target_os = "none", no_main, no_std)]

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod model;

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod view;

#[cfg(not(target_os = "none"))]
fn main() {}

cmf_look::glyph_slots!(2);

#[cfg(target_os = "none")]
mod device {
    use crate::{model::Model, view::View};
    use cmf_look::{self as look, Batch, Taps};
    use cmf_wp2_app::{Api, BUTTON, CROWN, PAUSE};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    fn main(api: &'static Api) -> i32 {
        let Some(lv) = api.lv() else {
            return -95;
        };

        let Some(mut b) = Batch::new() else {
            return -1;
        };

        if look::font(&mut b)
            .and_then(|_| b.submit(&lv))
            .is_err()
        {
            return 1;
        }

        let mut m = Model::default();
        let accent = look::accent(api);

        let Ok(mut view) = View::new(&mut b, &m, accent) else {
            return 2;
        };

        if b.knob(view.layer)
            .and_then(|_| b.submit(&lv))
            .is_err()
        {
            return 3;
        }

        let mut taps = Taps::new();

        loop {
            let Some(e) = api.event(u32::MAX) else {
                continue;
            };

            if matches!(e.kind, BUTTON | PAUSE) {
                taps.cancel();
            }

            if e.kind == BUTTON {
                return 0;
            }

            if e.kind == CROWN {
                continue;
            }

            let Some(o) = taps.event(&e, api.now()) else {
                continue;
            };

            if o == view.plus.obj {
                m.add();
            } else if o == view.minus.obj {
                m.subtract();
            } else {
                continue;
            }

            if view.update(&mut b, &m, accent).is_err()
                || b.submit(&lv).is_err()
            {
                b.clear();
            }
        }
    }
}