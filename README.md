<p align="center">
  <img src="assets/brand/anvilbrowser_banner.png" alt="AnvilBrowser Banner" width="100%" />
</p>

# AnvilBrowser v0.8.0

**Anvil Forge** ekosisteminin **Windows** için **Rust + Win32 + WebView2** ile geliştirilen, düşük bellek tüketimli, **Windows 11 Mica** cam efektli, dikey veya klasik üst sekmeli ve yerleşik reklam engelleyicili masaüstü web tarayıcısı.

*A lightweight Windows web browser built with Rust, native Win32 + Windows 11 Mica glass chrome, and WebView2, featuring a `Ctrl+Shift+P` Command Palette, full-page `anvil://` apps (`settings`, `passwords`, `history`, `downloads`), Chrome Bookmarks & Passwords import/export with a DPAPI-encrypted vault, Game/Flow Focus Mode, automatic tab sleeping, built-in ad blocking, split view, workspaces, and a SHA-256 fail-closed GitHub Releases auto-updater.*

> Marka varlıkları, uygulama simgeleri (`.ico`, PNG, SVG), koyu/açık logolar ve arayüz simge kataloğu için bkz. **[docs/BRAND_ASSETS.md](docs/BRAND_ASSETS.md)**.

---

## Öne Çıkan Özellikler / Highlights

- **v0.8.0 — Anti-Freeze, Kararlılık, Yer İmleri Çubuğu & Windows Hello:** 11 kilitlenme/donma darboğazı giderildi, Windows Hello şifre kasası kimlik doğrulaması ve `anvil://passwords` içinde `Siteye Git` / tıklanabilir site başlığı eklendi, 8 temalı isteğe bağlı **Yer İmleri Çubuğu** (`Ctrl+Shift+B`) ve `anvil://home` için 8 temaya uyumlu özel arama öneri listesi oluşturuldu.
- **v0.7.1 — 8 Temalı Yerel Modal Diyaloglar:** Tüm uygulama içi standart Windows `MessageBoxW` uyarıları (çoklu sekme / aktif indirme kapatma, güvenlik onayı, dışa aktarma & veritabanı uyarıları), `tiny-skia` + `cosmic-text` + `UpdateLayeredWindow` (`ULW_ALPHA`) ile çizilen, 8 temanın imza estetiğine ve WCAG AA (≥ 4.5:1) kontrastına uyan, kaydırılabilir metinli, klavye odaklı ve "Bir daha gösterme" onay kutulu yerel modal diyaloglarla değiştirildi.
- **v0.7.0 — 50 Noktalı Güvenlik, Performans & Arayüz İyileştirmesi:** Gizli mod izolasyonu (bağımsız geçici WebView2 profili, izin/geçmiş sızdırmama), `anvil://` sayfalarında tam DOM yamalama & tema uyumu, erişilebilirlik (`aria-live`, klavye sıralama, odak halkaları), asenkron dosya/profil tarama ve CSV dışa aktarma, Firefox `places.sqlite` yer imi içe aktarma, SQLite hazırlanmış sorgu önbellekleme (`prepare_cached`), sıfır-tahsisli reklam engelleyici istek sıcak yolu ve sıfır-boşta-CPU 60Hz animasyon zamanlayıcısı.

- **D1 Swiss Editorial & D5 Sunset Glass (8 Yerleşik Tema & İmza Kart Tasarımları):** İki tasarım ailesi altında WCAG AA (≥ 4.5:1) doğrulamalı **8 tema** — her biri `anvil://home` üzerinde kendine özgü kart geometrisi, arka plan dokusu ve `var(--anim-scale)` ile ölçeklenen hover/sürükleme mikro-animasyonlarına sahiptir: **D1 Swiss Editorial** (`D1` Swiss Editorial Ink: editoryal sütun çizgileri ve soldan uzayan Vermilion üst çizgi; `D1a` Swiss Obsidian Nocturne: mikro-nokta matris ve Signal Orange'a yanan L-köşe nişangâhlar; `D1b` Swiss Cobalt Blueprint: çift ölçekli milimetrik çizim ızgarası ve Cobalt köşe işaretleri; `D1c` Swiss Warm Newsprint: çizgi roman panel estetiği ve halftone dokusu) ile gerçek Windows 11 Mica cam efekti ve sıcak çift radyal ışıltılı **D5 Sunset Glass** (`D5` Golden-Hour Sunset Glass: altın kehribar specular sweep; `D5a` Dawn Apricot Light Glass: güneş ışığı prizma parıltısı; `D5b` Velvet Espresso & Copper: fırçalanmış bakır parıltısı; `D5c` Dusk Violet & Peach Glass: mor-şeftali çift tonlu hare). Eski v0.1.0–v0.5.0 `settings.json` temaları otomatik olarak en yakın D1/D5 temasına taşınır.
- **`Ctrl+Shift+P` Komut Paleti & Tam Sayfa `anvil://` Uygulamaları:** Açık sekmeler, yer imleri, geçmiş ve hızlı eylemler için `Ctrl+Shift+P` Komut Paleti; ayrıca tam sayfa `anvil://settings`, `anvil://passwords`, `anvil://history` ve `anvil://downloads` görünümleri.
- **Sol Kenar veya Klasik Üst Sekmeler:** Ayarlar'dan tek tıkla minimal sol dikey sekme rayı veya klasik Chrome tarzı üst yatay sekme şeridi arasında geçiş; gerçek site favicon'ları, çalışma alanı ipuçları ve yan yana bölünmüş görünüm (`Ctrl+Shift+S`).
- **Gruplanmış Yer İmi Kartlı Anasayfa (`anvil://home`) & URL Yıldızı:** Aktif temayla tam uyumlu buzlu cam anasayfa, kategori grupları, kart ekleme/taşıma/silme, üst çubuk Anasayfa düğmesi ve adres çubuğu içindeki tıklanabilir **Yer İmi Yıldızı** (`Ctrl+D`) ile hızlı klasör seçme popover'ı.
- **Canlı İndirmeler Açılır Paneli & Site İzin İstemi:** Üst çubuktaki İndirmeler simgesine tıklandığında açılan canlı ilerleme/duraklatma/iptal flyout paneli (gizli moddaki aktif indirmeler dahil) ve kamera, mikrofon, konum, bildirim gibi istekler için engelleyici olmayan uygulama içi **Site İzin İstemi**.
- **Tek Tıkla 10-Tarayıcılı Chromium İçe Aktarma & DPAPI Kasa:** Ayarlar (`anvil://settings`), Şifre Kasası (`anvil://passwords`), Ayarlar Çekmecesi ve `Ctrl+Shift+P` Komut Paleti üzerinden **10 Chromium tarayıcısını** (Chrome, Chrome Beta, Chrome Canary, Edge, Brave, Vivaldi, Chromium, Yandex, Opera, Opera GX) ve özel profil klasör adlarını otomatik keşfeden çoklu profil seçici (tek profil veya **Tüm Profilleri Birleştir**) ile **ayarlar** (`Preferences`), **yer imleri** (`Bookmarks`, `Bookmarks.bak`, `Account Bookmarks`, `Account Bookmarks.bak` ve Chrome 130+ `account_bookmark_bar` / `account_other` / `account_synced` hesap kökleri; dosya seçicide hem Netscape HTML hem `Bookmarks` JSON otomatik tanıma) ve **şifreleri** (hem `Login Data` hem **`Login Data For Account`**, canlı SQLite `-wal` sidecar desteğiyle, standart Windows DPAPI + CNG `bcrypt.dll` AES-256-GCM; Chrome 127+ `v20` App-Bound korumalı kayıtları atlayıp dürüstçe raporlar ve Ayarlar içindeki doğrudan **Şifre CSV'si İçe Aktar** düğmesine yönlendirir) aktarır. Şifreleri **Windows DPAPI** ile şifreleyerek saklar ve eşleşen sitelerde adres çubuğu yanındaki anahtar menüsünden tek tıkla otomatik doldurma/kopyalama sunar.
- **Oyun / Akış Odak Modu (`Ctrl+Alt+G`), Ekran Görüntüsü & Alan Adı Bazlı Yakınlaştırma:** Dikkati dağıtan tarayıcı öğelerini azaltıp arka plan yükünü hafifleten tek tuş odak modu, `Ctrl+Shift+X` ile anında PNG ekran görüntüsü alma ve her alan adı için ayrı yakınlaştırma düzeyini hatırlama.
- **Otomatik Sekme Uyutma (Memory Saver):** Pasif arka plan sekmelerini belirlenen süre sonunda otomatik uyutur; ses çalan, sabitlenen, aktif indirmesi olan, kaydedilmemiş form verisi (`form_dirty`) bulunan veya "Asla Uyutma" listesindeki alan adlarını korur.
- **Yerleşik Kalkan & Reklam Engelleyici:** `adblock` motoruyla site bazlı ve genel engelleme kontrolü, arka planda çevrimiçi filtre listesi güncelleme; Google Auth & Flow uyumluluğu.
- **SHA-256 Fail-Closed Otomatik Güncelleme:** GitHub `releases/latest` üzerinden sürüm denetimi, sıkı HTTPS alan adı doğrulaması, `SHA256SUMS.txt` ile **fail-closed** bütünlük doğrulaması, PE `MZ` + `Content-Length` kontrolü ve Inno Setup sessiz güncelleme.

## Klavye Kısayolları / Shortcuts

| Kısayol | İşlev |
| --- | --- |
| `Ctrl+T` / `Ctrl+W` | Yeni sekme / Sekmeyi kapat |
| `Ctrl+Shift+T` | Kapatılan sekmeyi geri aç |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Sonraki / Önceki sekme |
| `Ctrl+PgDn` / `Ctrl+PgUp` | Sonraki / Önceki sekme |
| `Ctrl+1` .. `Ctrl+9` | Sekmeye doğrudan git |
| `Ctrl+N` / `Ctrl+Shift+N` | Yeni pencere / Yeni gizli pencere |
| `Ctrl+Shift+P` | Komut Paletini aç (`Command Palette`) |
| `Ctrl+L` / `Alt+D` / `F6` | Adres çubuğuna odaklan |
| `Alt+Home` | Anasayfaya git (`anvil://home`) |
| `Alt+Sol` / `Alt+Sağ` | Geri / İleri |
| `F5` / `Ctrl+R` | Yenile |
| `Ctrl+Shift+R` / `Ctrl+F5` | Önbelleği atlayarak yenile (Hard Reload) |
| `Ctrl+H` | Geçmiş (`anvil://history`) |
| `Ctrl+J` | İndirmeler (`anvil://downloads`) |
| `Ctrl+,` | Ayarlar (`anvil://settings`) |
| `Ctrl+D` | Yer imi ekle / düzenle (`BookmarkPopover`) |
| `Ctrl+Shift+B` | Yer İmleri Çubuğunu göster / gizle |
| `Ctrl+Shift+X` | Ekran Görüntüsü Al (PNG) |
| `Alt+S` | Kenar çubuğunu aç/kapat |
| `Ctrl+Shift+S` | Bölünmüş görünümü aç/kapat |
| `Alt+M` | Aktif sekmeyi sessize al/aç |
| `Ctrl+Alt+G` | Oyun / Akış Odak Modu (`Game/Flow Focus Mode`) |
| `Ctrl+F` | Sayfa içinde bul |
| `F3` / `Ctrl+G` | Sonraki eşleşmeyi bul |
| `Shift+F3` / `Ctrl+Shift+G` | Önceki eşleşmeyi bul |
| `Ctrl+0` / `Ctrl++` / `Ctrl+-` | Yakınlaştırmayı sıfırla / Yakınlaştır / Uzaklaştır |
| `Ctrl+P` / `Ctrl+U` | Yazdır / Sayfa kaynağını görüntüle (`Ctrl+S` web uygulamalarına bırakılır) |
| `F11` / `F12` | Tam ekran / Geliştirici araçları |
| `Esc` | Açık paneli, adres çubuğunu veya tam ekranı kapat |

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
