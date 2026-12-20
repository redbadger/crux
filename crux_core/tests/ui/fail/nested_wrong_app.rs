//! SPIKE: nested effects. `#[effect(nested(app = A))]` on a variant that does
//! not hold the effect of `A` is a compile error.

use crux_core::{Command, macros::effect, render::RenderOperation};

mod account {
    use crux_core::{Command, macros::effect, render::RenderOperation};

    #[effect]
    pub enum Effect {
        Render(RenderOperation),
    }

    #[derive(Default)]
    pub struct App;

    impl crux_core::App for App {
        type Event = ();
        type Model = ();
        type ViewModel = ();
        type Effect = Effect;

        fn update(&self, _event: (), _model: &mut ()) -> Command<Effect, ()> {
            Command::done()
        }

        fn view(&self, _model: &()) {}
    }
}

mod profile {
    use crux_core::{macros::effect, render::RenderOperation};

    #[effect]
    pub enum Effect {
        Render(RenderOperation),
    }
}

#[effect]
pub enum Effect {
    Render(RenderOperation),
    #[effect(nested(app = account::App))]
    Account(profile::Effect),
}

fn main() {
    let _: Command<Effect, ()> = Command::done();
}
