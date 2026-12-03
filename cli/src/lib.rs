//
// Library surface of the CLI crate. Exposes the service client and its
// bounded live-intercept delivery helper so other crates (the web bridge)
// can drive the same RabbitMQ client protocol the TUI uses, without
// duplicating it. The binary (main.rs) keeps its own module tree.
//

pub mod intercept_live;
pub mod client;
pub mod acp;
