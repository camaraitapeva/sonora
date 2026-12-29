fn main() {
    println!("cargo:rerun-if-changed=assets/sonora.ico");
    println!("cargo:rerun-if-changed=assets/sonora.png");

    #[cfg(windows)]
    {
        if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
            let mut res = winresource::WindowsResource::new();
            res.set_icon("assets/sonora.ico");
            res.set("ProductName", "Sonora");
            res.set(
                "FileDescription",
                "Sonora - Transcritor Local de Reuniões e Sessões",
            );
            res.set("CompanyName", "Câmara Municipal de Itapeva");
            res.set(
                "LegalCopyright",
                "Copyright (c) 2026 Câmara Municipal de Itapeva e Thiago Lima",
            );
            res.set("OriginalFilename", "sonora-windows-x64.exe");
            res.compile()
                .expect("falha ao embutir ícone e metadados PE no executável Windows");
        }
    }
}
