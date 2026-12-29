use bloodshed_forge::ink;
use rune::{AppSpec, Cx, El, col, text};

#[derive(Default)]
struct State;

fn view(_: &State, _: &mut Cx<State>) -> El {
    col().w_full().h_full().center().fill(ink::VOID)
        .child(text(format!("Bloodshed, engine {}", bloodshed_engine::abi_version())).color(ink::BONE))
}

fn main() { rune::run(AppSpec::<State>::new("Bloodshed", (760.0, 480.0), State::default, view)); }
