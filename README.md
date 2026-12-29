# AnvilBrowser v0.1.0

**Anvil Forge** ekosisteminin **Windows** için **Rust + Win32 + WebView2** ile geliştirilen, düşük bellek tüketimli, dikey sekmeli ve yerleşik reklam engelleyicili masaüstü web tarayıcısı.

*A lightweight vertical-tab Windows web browser built with Rust, native Win32 chrome, and WebView2, featuring automatic tab sleeping, built-in ad blocking, split view, workspaces, and GitHub Releases auto-update.*

---

## Öne Çıkan Özellikler / Highlights

- **Dikey Sekmeler & Çalışma Alanları (Workspaces):** Sabitleme, sekme grupları arasında taşıma, sürükle-bırak sıralama, canlı sekme önizleme kartları ve yan yana bölünmüş görünüm (`Ctrl+Shift+S`).
- **Otomatik Sekme Uyutma (Memory Saver):** Pasif arka plan sekmelerini belirlenen süre sonunda otomatik uyutur; ses çalan, sabitlenen, aktif indirmesi olan veya "Asla Uyutma" listesindeki alan adlarını korur.
- **Yerleşik Kalkan & Reklam Engelleyici:** `adblock` motoruyla site bazlı ve genel engelleme kontrolü, arka planda çevrimiçi filtre listesi güncelleme; Google Auth & Flow uyumluluğu.
- **8 Yerleşik Tema (Win32 DWM + Özel Çizim):** OLED Karbon & Zümrüt, Gece Kalkanı, Buzlu Cam (Mica Glass), Stüdyo Kömürü & Mor, Gece İndigo & Kor, Sıcak Grafit & Kehribar, İskandinav Ferahlık, İsviçre Monokrom & Altın.
- **Gizlilik & Veri Yönetimi:** SQLite tabanlı yer imleri, geçmiş ve indirme listesi; diske kayıt yapmayan gizli pencere (`--private` / `Ctrl+Shift+N`).
- **Otomatik Güncelleme (GitHub Releases):** `api.github.com` kota sınırı olmadan (`403` içermeyen) `releases/latest` yönlendirmesi üzerinden sürüm denetimi, sıkı HTTPS alan adı doğrulaması, PE `MZ` + `Content-Length` bütünlük kontrolü ve Inno Setup sessiz güncelleme.

## Klavye Kısayolları / Shortcuts

| Kısayol | İşlev |
| --- | --- |
| `Ctrl+T` / `Ctrl+W` | Yeni sekme / Sekmeyi kapat |
| `Ctrl+Shift+T` | Kapatılan sekmeyi geri aç |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Sonraki / Önceki sekme |
| `Ctrl+1` .. `Ctrl+9` | Sekmeye doğrudan git |
| `Ctrl+L` | Adres çubuğuna odaklan |
| `Ctrl+B` | Kenar çubuğunu aç/kapat |
| `Ctrl+Shift+S` | Bölünmüş görünümü aç/kapat |
| `Ctrl+F` | Sayfa içinde bul |
| `Ctrl+D` | Yer imi ekle/kaldır |
| `Ctrl+Shift+N` | Yeni gizli pencere |
| `F5` / `Ctrl+R` | Yenile |
| `F11` / `F12` | Tam ekran / Geliştirici araçları |
| `Alt+Sol` / `Alt+Sağ` | Geri / İleri |

## Kurulum / Installation

- [GitHub Releases](https://github.com/mertdmrc8/AnvilBrowser/releases) sayfasından `AnvilBrowser-Setup-vX.Y.Z.exe` kurulum paketini indirip çalıştırın.
- Kurulum sonrasında yeni sürümler **Ayarlar → Güncelleme** bölümünden veya açılışta otomatik olarak denetlenir.

## Derleme ve Test / Build & Test

**Gereksinimler:** Windows 10/11 (x64), Rust toolchain, WebView2 Runtime, isteğe bağlı Inno Setup 6.

```powershell
cargo test
cargo clippy --all-targets -- -D warnings
cargo build --release
& "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe" installer\AnvilBrowser.iss
```

## Lisans / Bağlantılar

- Yayıncı: `mertdmrc8`
- Depo: https://github.com/mertdmrc8/AnvilBrowser
- Sorun Bildirimi: https://github.com/mertdmrc8/AnvilBrowser/issues
- Sürümler: https://github.com/mertdmrc8/AnvilBrowser/releases
