use vkey_config::ConfigSnapshot;
use vkey_engine::EngineConfig;
use vkey_methods::MethodSpec;

/// The active method: a built-in, one of the user's own, or Telex if it no longer exists.
pub fn active_method(snap: &ConfigSnapshot, custom: &[MethodSpec]) -> MethodSpec {
    MethodSpec::builtin(&snap.config.method)
        .or_else(|| custom.iter().find(|m| m.id == snap.config.method).cloned())
        .unwrap_or_else(vkey_methods::telex)
}

pub fn engine_config(snap: &ConfigSnapshot, custom: &[MethodSpec]) -> EngineConfig {
    snap.engine_config(active_method(snap, custom))
}
