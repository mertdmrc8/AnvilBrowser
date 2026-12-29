# AnvilBrowser — Marka Kimliği, Logo ve Simge Rehberi

**Seçilen Ana Tasarım:** **#7 — Çift Kanat 'A' Girdabı (*Vortex 'A'*)**  
Sıcak ateş (ergimiş altın → kor turuncu → yakut) ve soğuk buz (elektrik turkuaz → safir mavi → gece indigo) çift girdap halkası içinde keskin, 3D fasetli **"A"** monogramı ve yatay örs kirişi.

---

## 1. GitHub / README Banner

![AnvilBrowser Banner](../assets/brand/anvilbrowser_banner.png)

| Dosya | Boyut | Kullanım |
| --- | --- | --- |
| [`assets/brand/anvilbrowser_banner.png`](../assets/brand/anvilbrowser_banner.png) | `1280 × 400 px` | GitHub README üst görseli, sürüm duyuruları |
| [`assets/brand/anvilbrowser_banner.svg`](../assets/brand/anvilbrowser_banner.svg) | Vektör (`1280 × 400`) | Düzenlenebilir master kaynak |

---

## 2. Yatay Tam Logolar (Wordmark)

### Koyu Zemin (Dark Mode)

![AnvilBrowser Logo Dark](../assets/brand/anvilbrowser_logo_dark.png)

### Açık Zemin (Light Mode)

![AnvilBrowser Logo Light](../assets/brand/anvilbrowser_logo_light.png)

| Varyant | SVG (Vektör) | PNG (2× Retina — `1920 × 480`) |
| --- | --- | --- |
| **Koyu Zemin** | [`anvilbrowser_logo_dark.svg`](../assets/brand/anvilbrowser_logo_dark.svg) | [`anvilbrowser_logo_dark.png`](../assets/brand/anvilbrowser_logo_dark.png) |
| **Açık Zemin** | [`anvilbrowser_logo_light.svg`](../assets/brand/anvilbrowser_logo_light.svg) | [`anvilbrowser_logo_light.png`](../assets/brand/anvilbrowser_logo_light.png) |
| **Tek Renk (Monokrom)** | [`anvilbrowser_mark_mono.svg`](../assets/brand/anvilbrowser_mark_mono.svg) | `currentColor` uyumlu vektör damga |

---

## 3. Uygulama Simgesi (App Icon — `.ico`, PNG, SVG)

<p align="center">
  <img src="../assets/brand/anvilbrowser_icon_256.png" alt="AnvilBrowser App Icon" width="160" />
</p>

![AnvilBrowser Ölçek ve Monokrom Önizleme](../assets/brand/icon_scale_preview.png)

### Tüm Uygulama Simge Dosyaları

| Dosya Yolu | Format / Boyut | Entegrasyon / Görev |
| --- | --- | --- |
| [`installer/anvilbrowser.ico`](../installer/anvilbrowser.ico) | Multi-size ICO (`16, 24, 32, 48, 64, 128, 256 px`) | `build.rs` (Win32 EXE gömülü simge), `installer/AnvilBrowser.iss` (kurulum & kısayollar) |
| [`assets/anvilbrowser_icon.png`](../assets/anvilbrowser_icon.png) | PNG (`256 × 256 px`, şeffaf) | Anvil Suite standart simge yolu (`AnvilForge` / launcher uyumlu) |
| [`assets/anvilbrowser_icon.svg`](../assets/anvilbrowser_icon.svg) | SVG (`512 × 512` viewBox) | Ana vektör kaynak |
| [`assets/brand/anvilbrowser_icon_1024.png`](../assets/brand/anvilbrowser_icon_1024.png) | PNG (`1024 × 1024 px`) | Mağaza / yüksek çözünürlüklü baskı & tanıtım |
| [`assets/brand/anvilbrowser_icon_512.png`](../assets/brand/anvilbrowser_icon_512.png) | PNG (`512 × 512 px`) | Yüksek DPI tanıtım ve belge görselleri |
| [`assets/brand/anvilbrowser_icon_256.png`](../assets/brand/anvilbrowser_icon_256.png) | PNG (`256 × 256 px`) | Büyük masaüstü simgesi |
| [`assets/brand/anvilbrowser_icon_128.png`](../assets/brand/anvilbrowser_icon_128.png) | PNG (`128 × 128 px`) | Orta boy uygulama simgesi |
| [`assets/brand/anvilbrowser_icon_64.png`](../assets/brand/anvilbrowser_icon_64.png) | PNG (`64 × 64 px`) | Pencere / bildirim simgesi |
| [`assets/brand/anvilbrowser_icon_48.png`](../assets/brand/anvilbrowser_icon_48.png) | PNG (`48 × 48 px`) | Alt+Tab / görev çubuğu (yüksek DPI) |
| [`assets/brand/anvilbrowser_icon_32.png`](../assets/brand/anvilbrowser_icon_32.png) | PNG (`32 × 32 px`) | Standart Windows görev çubuğu |
| [`assets/brand/anvilbrowser_icon_24.png`](../assets/brand/anvilbrowser_icon_24.png) | PNG (`24 × 24 px`) | Araç çubuğu & küçük kısayollar |
| [`assets/brand/anvilbrowser_icon_16.png`](../assets/brand/anvilbrowser_icon_16.png) | PNG (`16 × 16 px`) | Pencere başlık çubuğu & favicon |

---

## 4. Yerleşik Arayüz Simgeleri (`assets/icons/` — 23 SVG)

Tüm tarayıcı arayüz simgeleri `viewBox="0 0 24 24"`, `stroke-width="1.8"` ve dinamik tema renklendirmesi için `stroke="currentColor"` standardıyla `src/ui/icons.rs` üzerinden `resvg` + `tiny-skia` ile rasterize edilir.

![AnvilBrowser Yerleşik Arayüz Simgeleri](../assets/brand/ui_icons_sheet.png)

### Kategori Bazlı Arayüz Simge Kataloğu

| Kategori | Simge ID (`IconId`) | Dosya | Kullanım Yeri |
| --- | --- | --- | --- |
| **Gezinme** | `Back` | [`assets/icons/back.svg`](../assets/icons/back.svg) | Geri git (`Alt+Sol`) |
| **Gezinme** | `Forward` | [`assets/icons/forward.svg`](../assets/icons/forward.svg) | İleri git (`Alt+Sağ`) |
| **Gezinme** | `Reload` | [`assets/icons/reload.svg`](../assets/icons/reload.svg) | Sayfayı yenile (`F5` / `Ctrl+R`) |
| **Gezinme** | `Home` | [`assets/icons/home.svg`](../assets/icons/home.svg) | Anasayfa (`anvil://home`) |
| **Adres & Güvenlik** | `Lock` | [`assets/icons/lock.svg`](../assets/icons/lock.svg) | HTTPS güvenli bağlantı göstergesi |
| **Adres & Güvenlik** | `Key` | [`assets/icons/key.svg`](../assets/icons/key.svg) | Parola yöneticisi / kimlik bilgileri |
| **Adres & Güvenlik** | `Globe` | [`assets/icons/globe.svg`](../assets/icons/globe.svg) | Varsayılan site / favicon yedek simgesi |
| **Adres & Güvenlik** | `Shield` | [`assets/icons/shield.svg`](../assets/icons/shield.svg) | Yerleşik reklam & izleyici engelleyici kalkanı |
| **Sekme & Düzen** | `Sidebar` | [`assets/icons/sidebar.svg`](../assets/icons/sidebar.svg) | Dikey kenar çubuğu aç/kapat (`Ctrl+B`) |
| **Sekme & Düzen** | `Split` | [`assets/icons/split.svg`](../assets/icons/split.svg) | Bölünmüş görünüm (`Ctrl+Shift+S`) |
| **Sekme & Düzen** | `Plus` | [`assets/icons/plus.svg`](../assets/icons/plus.svg) | Yeni sekme (`Ctrl+T`) |
| **Sekme & Düzen** | `Close` | [`assets/icons/close.svg`](../assets/icons/close.svg) | Sekme / panel kapat (`Ctrl+W`) |
| **Sekme & Düzen** | `Pin` | [`assets/icons/pin.svg`](../assets/icons/pin.svg) | Sabitlenmiş sekme |
| **Sekme & Düzen** | `Audio` | [`assets/icons/audio.svg`](../assets/icons/audio.svg) | Ses çalan sekme göstergesi |
| **Sekme & Düzen** | `Sleep` | [`assets/icons/sleep.svg`](../assets/icons/sleep.svg) | Uyutulmuş sekme (Memory Saver) |
| **Çalışma Alanları** | `WsGeneral` | [`assets/icons/ws_general.svg`](../assets/icons/ws_general.svg) | Genel çalışma alanı |
| **Çalışma Alanları** | `WsVideo` | [`assets/icons/ws_video.svg`](../assets/icons/ws_video.svg) | Video / medya çalışma alanı |
| **Çalışma Alanları** | `WsGame` | [`assets/icons/ws_game.svg`](../assets/icons/ws_game.svg) | Oyun çalışma alanı |
| **Ayarlar & Menü** | `Settings` | [`assets/icons/settings.svg`](../assets/icons/settings.svg) | Ayarlar penceresi / sekmesi |
| **Ayarlar & Menü** | `Menu` | [`assets/icons/menu.svg`](../assets/icons/menu.svg) | Ana tarayıcı menüsü |
| **Pencere Denetimi** | `WinMin` | [`assets/icons/win_min.svg`](../assets/icons/win_min.svg) | Pencereyi simge durumuna küçült |
| **Pencere Denetimi** | `WinMax` | [`assets/icons/win_max.svg`](../assets/icons/win_max.svg) | Pencereyi büyüt / geri yükle |
| **Pencere Denetimi** | `WinClose` | [`assets/icons/win_close.svg`](../assets/icons/win_close.svg) | Pencereyi kapat |

---

## 5. Renk Paleti & Kullanım Kuralları

### Marka Renk Token'ları

| Rol | Renk Adı | Hex Kodu | Kullanım |
| --- | --- | --- | --- |
| **Sıcak Kıvılcım (Başlangıç)** | Molten Yellow | `#FDE047` | Üst ateş yayı parıltısı |
| **Sıcak Ana Vurgu** | Forge Orange | `#F97316` | Ateş yayı & yatay örs kirişi |
| **Sıcak Derin Gölge** | Ruby Ember | `#BE123C` | Ateş yayı gölge geçişi |
| **Soğuk Kıvılcım (Başlangıç)** | Arctic Cyan | `#67E8F9` | Buz yayı parlak kenarı |
| **Soğuk Ana Vurgu** | Electric Sapphire | `#3B82F6` | Buz yayı & 'A' sağ faseti |
| **Soğuk Derin Gölge** | Midnight Indigo | `#312E81` | Buz yayı alt geçişi |
| **Çekirdek Zemin** | Obsidian Core | `#0B0F1D` | Simge çekirdeği & koyu arka plan |
| **Metin / Platin** | Pure Frost | `#F8FAFC` | 'A' sol faseti & koyu zemin metni |

### Kullanım ve Boşluk Kuralları

- **Minimum Boyut:** Dijitalde uygulama simgesi için `16 × 16 px`, yatay wordmark için genişlik en az `180 px`.
- **Güvenli Alan (Clear Space):** Simge veya logo çevresinde en az simge yüksekliğinin `%20`'si kadar boşluk bırakın.
- **Bozmama:** En-boy oranını (`1:1` simge, `4:1` yatay logo) değiştirmeyin, ek dış çerçeve veya yapay gölge eklemeyin.
- **Kod Entegrasyonu:**
  - `installer/anvilbrowser.ico` → `build.rs` üzerinden `anvil-browser.exe` içine ve `installer/AnvilBrowser.iss` üzerinden kurulum/kısayollara otomatik gömülür.
  - `src/home_page.rs` → Anasayfa üst çubuğundaki `.logo` alanı doğrudan satır içi (CSP-uyumlu, harici bağımlılıksız) **Vortex 'A'** SVG markasını kullanır.
