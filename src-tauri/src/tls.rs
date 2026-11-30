//! Select the process TLS provider before any HTTP/WebSocket clients are built.
pub(crate) fn initialize() {
    // Cargo feature unification enables both ring and aws-lc-rs. Rustls cannot
    // choose implicitly. An existing installed provider is safe to retain.
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
}

#[cfg(test)]
mod tests {
    #[test]
    fn startup_provider_is_ready_before_network_clients() {
        const CHILD: &str = "ORCA_TLS_STARTUP_TEST_CHILD";
        if std::env::var_os(CHILD).is_some() {
            // Fresh process: another test (notably Treasury) cannot mask ordering.
            assert!(rustls::crypto::CryptoProvider::get_default().is_none());
            super::initialize();
            super::initialize();
            assert!(rustls::crypto::CryptoProvider::get_default().is_some());
            let _ = rustls::ClientConfig::builder();
            reqwest::Client::builder().use_rustls_tls().build().unwrap();
            return;
        }
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "tls::tests::startup_provider_is_ready_before_network_clients",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
}
