use super::*;

const SKY: Color = Color::hex(0x49cfff);
const AQUA: Color = Color::hex(0x38f4ee);
const SEAFOAM: Color = Color::hex(0x65ffbf);

fn disc(c: Vec2, diameter: f32) -> Rect {
    Rect::from_center_size(c, Vec2::splat(diameter))
}

// Keep the outside perfectly circular. The ripples travel through the interior
// with a delay between layers; speech increases their displacement.
fn ripple(angle: f32, layer: f32, time: f32, level: f32) -> f32 {
    let phase = time * 1.65 - layer * 0.6;
    let wave = (2. * angle - phase).sin() + 0.32 * (4. * angle + phase * 1.3).sin();
    let drift = (angle + time * 1.18 + layer * 0.42).cos();
    0.806 - 0.227 * layer + (0.032 + 0.016 * level) * wave + (0.041 + layer * 0.028) * drift
}

pub(super) fn logo(ui: &mut Ui, c: Vec2, size: f32, time: f32, level: f32) {
    let level = level.clamp(0., 1.);
    let mut p = ui.painter();
    let body = disc(c, size);
    p.shadow(
        body,
        Corner::Capsule,
        size * 0.18,
        SKY.fade(0.18 + 0.18 * level),
    );
    p.gradient(
        body,
        Corner::Capsule,
        Color::hex(0x1bafff),
        Color::hex(0x0b24b6),
        vec2(0.45, 1.),
    );
    p.gradient(
        disc(c, size * 0.76),
        Corner::Capsule,
        Color::hex(0x1440da),
        Color::hex(0x039cff),
        vec2(-0.3, 1.),
    );
    let segments = if size > 80. { 96 } else { 36 };
    for (i, color) in [SKY, AQUA, SEAFOAM].into_iter().enumerate() {
        let k = i as f32;
        let point = |angle: f32| {
            let r = size * 0.5 * ripple(angle, k, time, level);
            c + vec2(angle.cos(), angle.sin()) * r
        };
        let mut last = point(0.);
        for n in 1..=segments {
            let a = n as f32 * TAU / segments as f32;
            let next = point(a);
            let light = 0.5 + 0.5 * (a - time * 1.8 + k * 1.6).cos();
            let width = size * (0.034 + 0.046 * light);
            let tone = Color::hex(0x1183ff).lerp(color, 0.36 + 0.64 * light);
            p.line(
                last,
                next,
                width.max(0.9),
                tone.lerp(WHITE, light.powi(6) * 0.56),
            );
            last = next;
        }
    }
}

pub(super) fn orbit(ui: &mut Ui, c: Vec2, size: f32, time: f32) {
    let mut p = ui.painter();
    let body = disc(c, size);
    p.shadow(body, Corner::Capsule, size * 0.24, AQUA.fade(0.22));
    p.gradient(
        body,
        Corner::Capsule,
        Color::hex(0x179afa),
        Color::hex(0x0a36ac),
        vec2(0.5, 1.),
    );
    // The foreshortened halves pass behind the lit core. Each orbit has its
    // own inclination and angular velocity; the outer one stays nearly face-on.
    for front in [false, true] {
        if front {
            p.shadow(
                disc(c, size * 0.38),
                Corner::Capsule,
                size * 0.18,
                AQUA.fade(0.72),
            );
            p.gradient(
                disc(c, size * 0.34),
                Corner::Capsule,
                WHITE,
                AQUA,
                vec2(0.3, 1.),
            );
        }
        for (i, color) in [SKY, AQUA, SEAFOAM].into_iter().enumerate() {
            let k = i as f32;
            let phase = time * (1.7 + k * 0.37) + k * TAU / 3.;
            let tilt = 0.86 - k * 0.22 + (0.1 + 0.04 * k) * phase.sin();
            let axis = k * TAU / 6. + time * [0.85, -1.12, 1.38][i] + 0.2 * phase.cos();
            let (sin, cos) = axis.sin_cos();
            let point = |a: f32| {
                let (y, x) = a.sin_cos();
                let scale = size * (0.467 - k * 0.052) / (1. - 0.065 * y);
                c + vec2(x * cos - y * tilt * sin, x * sin + y * tilt * cos) * scale
            };
            let mut last = point(0.);
            for n in 1..=16 {
                let angle = n as f32 * TAU / 32. * if front { 1. } else { -1. };
                let next = point(angle);
                let z = angle.sin();
                let ink = color.lerp(WHITE, 0.62 * z.max(0.)).fade(0.76 + 0.24 * z);
                p.line(last, next, size * (0.044 + 0.014 * z), ink);
                last = next;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "lab")]
    #[test]
    #[ignore = "needs LAB_OUT and a GPU"]
    fn mark_frames() {
        struct Phases;
        impl App for Phases {
            fn update(&mut self, ctx: &mut Context, _: &FrameInfo) {
                let area = ctx.screen;
                let id = Id::new("dj-marks");
                let layer = ctx.layer(id, Order::Popover);
                let mut ui = Ui::new(ctx, layer, id, area);
                ui.painter().fill(area, 0., Color::hex(0x171728));
                ui.painter()
                    .fill(sub(area, 0., 44., area.width(), 44.), 0., BLUE);
                for i in 0..8 {
                    let x = 22. + 44. * i as f32;
                    let time = i as f32 * 0.4;
                    logo(&mut ui, vec2(x, 22.), 28., time, 0.);
                    orbit(&mut ui, vec2(x, 66.), 24., time);
                }
            }
        }
        let out = PathBuf::from(std::env::var_os("LAB_OUT").unwrap());
        std::fs::create_dir_all(&out).unwrap();
        let mut host = rust_glass::headless::Headless::new(1408, 352, 4.).unwrap();
        host.step(&mut Phases, 1. / 60., &[]);
        image::RgbaImage::from_raw(1408, 352, host.pixels())
            .unwrap()
            .save(out.join("dj-marks.png"))
            .unwrap();
    }

    #[test]
    fn waves_stay_nested_inside_the_disc() {
        for t in 0..240 {
            for a in 0..72 {
                let radii =
                    [0., 1., 2.].map(|i| ripple(a as f32 * TAU / 72., i, t as f32 / 12., 1.));
                assert!(radii[0] + 0.08 < 1.);
                assert!(radii[2] > 0.18);
                assert!(radii.windows(2).all(|pair| pair[0] - pair[1] > 0.12));
            }
        }
    }
}
