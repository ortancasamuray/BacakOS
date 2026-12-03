//! xdg-desktop-portal dosya seçicisi (ashpd). Portal arka ucu yoksa `Err`
//! döner; uygulama o zaman kendi yol giriş penceresini gösterir.

use std::path::PathBuf;

use ashpd::desktop::file_chooser::{FileFilter, OpenFileRequest, SaveFileRequest};

pub enum Secim {
    Dosya(PathBuf),
    Vazgecildi,
    PortalYok,
}

fn calistir<F: std::future::Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread().enable_all().build().expect("tokio").block_on(f)
}

fn suzgecler() -> [FileFilter; 3] {
    [
        FileFilter::new("Belgeler (.docx, .txt)").glob("*.docx").glob("*.txt"),
        FileFilter::new("Word belgesi (.docx)")
            .mimetype("application/vnd.openxmlformats-officedocument.wordprocessingml.document")
            .glob("*.docx"),
        FileFilter::new("Düz metin (.txt)").mimetype("text/plain").glob("*.txt"),
    ]
}

fn sonuc(r: ashpd::Result<ashpd::desktop::file_chooser::SelectedFiles>) -> Secim {
    match r {
        Ok(s) => s.uris().iter().find_map(|u| u.to_file_path().ok()).map_or(Secim::Vazgecildi, Secim::Dosya),
        Err(ashpd::Error::Response(ashpd::desktop::ResponseError::Cancelled)) => Secim::Vazgecildi,
        Err(e) => {
            eprintln!("yazit: dosya seçici portalı kullanılamadı: {e}");
            Secim::PortalYok
        }
    }
}

/// Bloklar: UI iş parçacığı dışında çağırın.
pub fn ac_sec() -> Secim {
    calistir(async {
        let mut istek = OpenFileRequest::default().title("Belge aç").modal(true);
        for s in suzgecler() {
            istek = istek.filter(s);
        }
        sonuc(istek.send().await.and_then(|r| r.response()))
    })
}

/// Bloklar: UI iş parçacığı dışında çağırın.
pub fn kaydet_sec(onerilen_ad: &str) -> Secim {
    calistir(async {
        let mut istek = SaveFileRequest::default().title("Farklı kaydet").modal(true).current_name(onerilen_ad);
        for s in suzgecler().into_iter().skip(1) {
            istek = istek.filter(s);
        }
        sonuc(istek.send().await.and_then(|r| r.response()))
    })
}

/// Bloklar: UI iş parçacığı dışında çağırın.
pub fn resim_sec() -> Secim {
    calistir(async {
        let istek = OpenFileRequest::default().title("Resim ekle").modal(true).filter(
            FileFilter::new("Resimler (PNG, JPEG, GIF, BMP)")
                .mimetype("image/png")
                .mimetype("image/jpeg")
                .mimetype("image/gif")
                .mimetype("image/bmp")
                .glob("*.png")
                .glob("*.jpg")
                .glob("*.jpeg")
                .glob("*.gif")
                .glob("*.bmp"),
        );
        sonuc(istek.send().await.and_then(|r| r.response()))
    })
}

/// Bloklar: UI iş parçacığı dışında çağırın.
pub fn metin_sec() -> Secim {
    calistir(async {
        let mut istek = OpenFileRequest::default().title("Dosyadan metin ekle").modal(true);
        for s in suzgecler() {
            istek = istek.filter(s);
        }
        sonuc(istek.send().await.and_then(|r| r.response()))
    })
}

fn anahtar_suzgeci() -> FileFilter {
    FileFilter::new("Yazıt açık anahtarı (.yazit-anahtar)").glob("*.yazit-anahtar")
}

/// Bloklar: UI iş parçacığı dışında çağırın.
pub fn anahtar_ac_sec() -> Secim {
    calistir(async {
        let istek = OpenFileRequest::default().title("Kişi ekle: açık anahtar dosyası").modal(true).filter(anahtar_suzgeci());
        sonuc(istek.send().await.and_then(|r| r.response()))
    })
}

/// Bloklar: UI iş parçacığı dışında çağırın.
pub fn anahtar_kaydet_sec(onerilen_ad: &str) -> Secim {
    calistir(async {
        let istek = SaveFileRequest::default().title("Açık anahtarı dışa aktar").modal(true).current_name(onerilen_ad).filter(anahtar_suzgeci());
        sonuc(istek.send().await.and_then(|r| r.response()))
    })
}

/// Bloklar: UI iş parçacığı dışında çağırın.
pub fn pdf_kaydet_sec(onerilen_ad: &str) -> Secim {
    calistir(async {
        let istek = SaveFileRequest::default()
            .title("PDF olarak kaydet")
            .modal(true)
            .current_name(onerilen_ad)
            .filter(FileFilter::new("PDF belgesi (.pdf)").glob("*.pdf"));
        sonuc(istek.send().await.and_then(|r| r.response()))
    })
}
