//! rusty1v1: the client binary (the client itself is the `rusty1v1_client` library).
#![forbid(unsafe_code)]

fn main() -> bevy::app::AppExit {
    rusty1v1_client::main(Default::default())
}
