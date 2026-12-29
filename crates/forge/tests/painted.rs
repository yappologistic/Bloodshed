//! What a machine without a graphics driver shows. Its painter leaves every shader out.

use bloodshed_forge::skin::{CHAIN, Channel, Slider};
use bloodshed_forge::{Fill, Look, Quality, Skin, Vein, wear};
use rune::render::cpu_boot::{CpuPainter, Scene, Target};
use rune::{App, AppSpec, Color, Cx, El, Env, el};

struct Shown(Box<dyn Fn() -> El>);

fn view(s: &Shown, _: &mut Cx<Shown>) -> El {
    el().w_full().h_full().fill(Color { r: 0.02, g: 0.001, b: 0.002, a: 1.0 }).child(s.0())
}

const SIZE: (u32, u32) = (200, 48);

fn painted(name: &str, level: f32, quality: Quality) -> Vec<u8> {
    let size = (SIZE.0 as f32, SIZE.1 as f32);
    let w = size.0;
    let look = Look { quality, reduced: true };
    let (fill, vein) = (Fill::new(), Vein::new());
    fill.at(level);
    vein.progress(level);
    let el: Box<dyn Fn() -> El> = match name {
        "row" => Box::new(move || fill.el(look, w, size.1, 8.0)),
        "chain" => Box::new(move || fill.chain(w)),
        "slider" => {
            let slider = Slider::new(level);
            Box::new(move || slider.el(level, w))
        }
        "channel" => {
            let channel = Channel::new(level);
            Box::new(move || channel.el(look, w))
        }
        _ => Box::new(move || vein.el(look, w)),
    };
    let spec = AppSpec::new("Painted", size, || unreachable!(), view);
    let mut rt = App::new(spec).init(move || Shown(el)).headless_runtime(size, Env::new(true, 1.0));
    for _ in 0..90 {
        rt.frame(1.0 / 30.0);
    }
    let core = rt.core_mut();
    let mut painter = CpuPainter::new(1);
    painter.fill_masks(&mut core.text.atlas);
    let scene = Scene::new(&core.instances, &core.text.atlas, &core.images, SIZE, [0.0; 4]).degraded(true);
    let mut px = vec![0; (SIZE.0 * SIZE.1 * 4) as usize];
    painter.paint(&scene, &mut Target::with_stride(&mut px, SIZE.0, SIZE.1, SIZE.0 as usize * 4)).unwrap();
    px
}

#[test]
fn a_level_can_be_read_without_shaders() {
    assert!(CHAIN < SIZE.1 as f32);
    for skin in Skin::ALL {
        wear(skin);
        for quality in [Quality::Full, Quality::Low] {
            for name in ["row", "chain", "slider", "channel", "vein"] {
                let [low, high] = [0.2, 0.8].map(|level| painted(name, level, quality));
                let changed = low.chunks(4).zip(high.chunks(4));
                // Enough of it, by enough: 30 of the 255 steps in one colour.
                let changed = changed.filter(|(a, b)| (0..3).any(|i| a[i].abs_diff(b[i]) > 30)).count();
                assert!(changed > 100, "{}: {name} in {quality:?} changes {changed} pixels", skin.key());
            }
        }
    }
}
