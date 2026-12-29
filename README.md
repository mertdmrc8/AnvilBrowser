<p align="center">
  <img src="assets/brand/anvilbrowser_banner.png" alt="AnvilBrowser Banner" width="100%" />
</p>

# AnvilBrowser v0.3.0

**Anvil Forge** ekosisteminin **Windows** için **Rust + Win32 + WebView2** ile geliştirilen, düşük bellek tüketimli, **Liquid Glass** tasarımlı, dikey veya klasik üst sekmeli ve yerleşik reklam engelleyicili masaüstü web tarayıcısı.

*A lightweight Windows web browser built with Rust, native Win32 Liquid Glass chrome, and WebView2, featuring 60fps zero-idle-CPU animations, left-rail or classic top tabs, a DPAPI-encrypted Google/Chrome CSV password vault, grouped bookmark home page, real site favicons, automatic tab sleeping, built-in ad blocking, split view, workspaces, and GitHub Releases auto-update.*

> Marka varlıkları, uygulama simgeleri (`.ico`, PNG, SVG), koyu/açık logolar ve arayüz simge kataloğu için bkz. **[docs/BRAND_ASSETS.md](docs/BRAND_ASSETS.md)**.

---

## Öne Çıkan Özellikler / Highlights

- **Liquid Glass Arayüz & 60 FPS Akıcı Animasyonlar:** Yeni **Liquid Glass** ve **Aurora Glass** dahil **10 yerleşik tema** (WCAG AA doğrulamalı), 1px specular parlama, kenar çubuğu genişleme, aktif sekme kayması, odak halesi ve açılır panel fade/slide geçişleri — boşta **%0 CPU**.
- **Sol Kenar veya Klasik Üst Sekmeler:** Ayarlar'dan tek tıkla minimal sol dikey sekme rayı veya klasik Chrome tarzı üst yatay sekme şeridi arasında geçiş; gerçek site favicon'ları, çalışma alanı ipuçları ve yan yana bölünmüş görünüm (`Ctrl+Shift+S`).
- **Gruplanmış Yer İmi Kartlı Anasayfa (`anvil://home`):** Aktif temayla tam uyumlu buzlu cam anasayfa, kategori grupları, kart ekleme/taşıma/silme ve üst çubuk Anasayfa düğmesi.
- **Google / Chrome Şifre İçe Aktarma & DPAPI Şifre Kasası:** Google Şifre Yöneticisi / Chrome `.csv` dışa aktarımını tek tıkla içe aktarır, şifreleri **Windows DPAPI** ile şifreleyerek saklar; eşleşen sitelerde adres çubuğu yanındaki anahtar menüsünden tek tıkla otomatik doldurma/kopyalama sunar.
- **6 Kategorili Geniş Ayarlar Paneli:** Genel & Başlangıç, Görünüm & Düzen, Şifreler, Performans & Uyku, Gizlilik & Reklam Engelleyici, İndirme & Güncelleme.
- **Otomatik Sekme Uyutma (Memory Saver):** Pasif arka plan sekmelerini belirlenen süre sonunda otomatik uyutur; ses çalan, sabitlenen, aktif indirmesi olan veya "Asla Uyutma" listesindeki alan adlarını korur.
- **Yerleşik Kalkan & Reklam Engelleyici:** `adblock` motoruyla site bazlı ve genel engelleme kontrolü, arka planda çevrimiçi filtre listesi güncelleme; Google Auth & Flow uyumluluğu.
- **Otomatik Güncelleme (GitHub Releases):** `releases/latest` yönlendirmesi üzerinden sürüm denetimi, sıkı HTTPS alan adı doğrulaması, PE `MZ` + `Content-Length` bütünlük kontrolü ve Inno Setup sessiz güncelleme.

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
