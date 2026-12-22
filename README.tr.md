# Lapse

[English](README.md) | **Türkçe** | Web sitesi: <https://canersin.github.io/Lapse/>

Linux ve Windows için Rust ile yazılmış bir oyun replay kaydedici ve klip düzenleyici.

Lapse, ekranının son birkaç dakikasını bir arabellekte tutar. Bir tuşa basarsın, o arabellek
klip olarak kaydedilir ve oynadığın oyuna ait klasöre yerleştirilir. Sonra
kırpar, Discord için ya da dikey video olarak dışa aktarır ya da bir link
paylaşırsın; hepsi aynı pencereden.

Linux'ta kayıt [gpu-screen-recorder](https://git.dec05eba.com/gpu-screen-recorder/about/) ile yapılır;
ekran kartında kodlar, bu yüzden kare hızına etkisi çok azdır.
Lapse Wayland ve X11'de çalışır. Windows'ta ekranı Windows Graphics Capture ile
yakalar ve kendisi ekran kartında kodlar; ayrıntılar için
[Windows](#windows) bölümüne bak.

![Lapse ana ekranı](docs/screenshots/01-home.png)

- [Özellikler](#özellikler)
- [Ekran görüntüleri](#ekran-görüntüleri)
- [Kurulum](#kurulum)
- [İlk açılış](#i̇lk-açılış)
- [Klavye kısayolları](#klavye-kısayolları)
- [Komut satırı](#komut-satırı)
- [Ayarlar](#ayarlar)
- [Klip Düzenleyici](#klip-düzenleyici)
- [Paylaşım](#paylaşma)
- [Sesle Tetikleme](#sesle-tetikleme)
- [Discord durumu](#discord-durumu)
- [Otomatik klip](#otomatik-klip)
- [Çift GPU ile Kayıt](#çift-gpu-ile-kayıt)
- [Nasıl çalışır](#nasıl-çalışır)
- [Dosyalar ve klasörler](#dosyalar-ve-klasörler)
- [Sorun giderme](#sorun-giderme)
- [Sorun bildirme](#sorun-bildirimi)
- [Kaldırma](#kaldırma)
- [Kaynaktan derleme](#kaynak-koddan-derleme)
- [Lisans](#lisans)

## Özellikler

- RAM'de veya diskte tutulan **Replay Buffer**; birkaç saniyeden bir saate kadar.
- H.264, HEVC veya AV1 ile **donanım kodlama** (AMD ve Intel'de VAAPI, NVIDIA'da NVENC), isteğe bağlı HDR.
- Wayland'daki oyunlarda (GlobalShortcuts portalı ile) ve X11'de çalışan **genel kısayollar**; portalı olmayan masaüstlerinde (Sway, Hyprland) klavyeyi doğrudan okuyarak. Fare yan tuşları da kısayol olabilir.
- **Oyun kumandası kısayolu**: kumandada bir tuş kombinasyonunu basılı tutarak replay kaydet.
- **Oyun algılama**: Steam oyunları app id'leri ile tanınır, her oyunun kendi klip klasörü ve kapağı olur. Lapse'in bilmediği oyunları elle ekleyebilirsin. Kütüphane her oyunu simgesiyle gösterir; simge Discord'un herkese açık oyun listesinden, orada olmayan oyunlar için Lutris'ten alınır. Sadece oyunun adı aranır; simgeler `~/.cache/lapse/game-icons` içinde saklanır.
- **Sadece oyunlar modu**: arabellek yalnızca bir oyun açıkken çalışır.
- Counter-Strike 2, Dota 2 ve League of Legends için oyunların resmi arayüzleri üzerinden **otomatik klip**.
- Masaüstü sesi ve mikrofon için **ayrı ses kanalları**, isteğe bağlı olarak uygulama başına bir kanal (oyun, Discord, müzik); böylece sonra her birini kısabilir ya da kapatabilirsin.
- **Mikrofon gürültüsü bastırma** (Linux) ve yumuşak sınırlayıcılı mikrofon takviyesi.
- **Sesle Tetikleme**: kaydettiğin bir kelimeyi söyle, klip kaydedilsin, bir şeye basma.
- Film şeritli zaman çizelgesi, geri al, parça kesme, hız ve ağır çekim, dondur ve geri sar anları, geçişler, renk ve bulanıklık, metin, sticker, resim, video ve ses katmanları, açılış/kapanış kartı, mikrofon temizleme ve her ses kanalına ayrı ses seviyesi olan **Klip Düzenleyici**. Yaptığın düzenlemeler, klibi bir sonraki açtığında korunur.
- **Dışa aktarmalar**: kayıpsız kesim, kesin kesim, Discord (10 MB altı), dikey 9:16 (kırpılmış ya da bulanık doldurmali), GIF ve MP3.
- Herkese açık link (Cloudflare tunnel), yükleme linki (catbox.moe veya kendi ShareX yükleyicin), Discord webhook'u veya Streamable üzerinden **paylaşım**. Büyük klipler önce boyut küçültülerek sığdırılır.
- **Discord durumu**: profilinde oyunun kapağı ile "Counter-Strike 2 with Lapse".
- Pencere boyutu değişince yerine kayan kartlar, sürükleyerek istediğin sıraya koyabileceğin oyun listeleri (oyun açık değilken kaydedilenler **Desktop** listesine gider), arama, favoriler, notlar ve etiketler, yeniden adlandırma, birden çok klibi tek klipte birleştirme ve isteğe bağlı depolama sınırı olan **Kütüphane**.
- Ses ve görüntü zamanla ayrışan kurulumlar için **ses senkronu** düzeltmesi.
- **Çift GPU ile Kayıt**: bir ekran kartında oyna, diğerinde kodla.
- **Kendini onaran kaydedici**: gpu-screen-recorder çökerse (driver reset, monitör çıkarıldı) Lapse onu yeniden başlatır. Kapatılmış monitör beklenir, doğrudan yakalama başlatılamazsa (şifresi yoksa, Steam Deck'teki gibi) Lapse ekran paylaşımı üzerinden kaydeder.
- Kısayolların yaptığı her şeyi yapan **komut satırı**; betikler ve pencere yöneticisi bağlamaları için.
- Pencereden veya `lapse report` ile **sorun bildirimleri**: sistem ayrıntıların ve güncel logların olan bir rapor dosyası, önceden doldurulmuş bir GitHub issue.
- **Yeni arayüz (beta)**: yeniden düzenleyebildiğin, boş kalan yeri son kliplerin doldurduğu kart ana sayfası, panelleri sürükleyip taşıdığın bir klip düzenleyici ve pencerenin her kenarına koyabileceğin menü.
- **Mini oynatıcı**: oynayan bir klip, düzenleyiciden çıktığında küçük olarak çalmaya devam eder. Pencerede istediğin yere sürükleyebilirsin; resim içinde resim düğmesi onu ayrı bir pencereye alır ve geri getirir.
- Tarayıcıdaki gibi tüm pencereyi **yakınlaştırma**: Ctrl ile + / - / 0 ya da Ctrl ile fare tekerleği. Seviye bir an üstte görünür ve kalıcıdır.
- İngilizce ve Türkçe arayüz, paletler, kendi tema rengin ya da duvar kâğıdını veya masaüstü vurgu rengini izleyen renkler.

## Ekran görüntüleri

Klip kırpma: seçim başlangıcını ve bitişini oynarken film şerit üzerinde sürükle. Altındaki iki sürenin yanındaki düğmeler başlangıcı ya da bitişi videonun o anki yerine taşır, **Son 10 / 15 / 30 s** klibin sonunu bırakır, **Tüm klip** seçimi geri alır.

![Düzenleyicide klip kırpma](docs/screenshots/trim-demo.gif)

Oyuna göre filtrelenmiş Kütüphane ve paylaşım menüsü.

![Klip kütüphanesine göz atma](docs/screenshots/library-demo.gif)

Ayar sekmeleri.

![Ayarlar arasında gezinme](docs/screenshots/settings-demo.gif)

| | |
|---|---|
| ![Klip kütüphanesi](docs/screenshots/02-library.png) | ![Paylaşım menüsü](docs/screenshots/03-share-menu.png) |
| ![Klip Düzenleyici](docs/screenshots/04-editor.png) | ![Kayıt ayarları](docs/screenshots/05-settings-recording.png) |
| ![Oyun ayarları](docs/screenshots/06-settings-games.png) | ![Ses ayarları](docs/screenshots/07-settings-audio.png) |
| ![Hakkında ve sorun bildirimleri](docs/screenshots/08-about.png) | |

## Kurulum

Lapse çalışırken bu programlara ihtiyaç duyar. Aşağıdaki paketler bunları senin
için kurar (.deb, .rpm, AppImage ve Flatpak'in içinde gpu-screen-recorder gelir);
düz binary ile kullanacaksan kendin kurmalısın.

| Program | Ne için gerekli | Gerekli mi |
|---|---|---|
| `gpu-screen-recorder` | Kayıt | Evet |
| `ffmpeg` (`ffprobe` ile) | Kırpma, dışa aktarma, küçük resimler | Evet |
| `xdg-desktop-portal` (masaüstünün backend'i ile) veya `zenity` | Dosya diyalogları | Önerilir |
| `cloudflared` | Herkese açık paylaşım linkleri | Hayır, Lapse ilk paylaştığında indirir |

### Arch Linux ve türevleri (AUR)

İki paket var. `yay` veya `paru` gibi bir AUR helper kullan.

Makinede en güncel kaynaktan derlenir:

```bash
yay -S lapse-git
```

Derlenmiş binary, derleme yok:

```bash
yay -S lapse-bin
```

Güncellemeler normal sistem güncellemesiyle gelir (`yay -Syu`).

### Debian, Ubuntu, Linux Mint, Pop!_OS (.deb)

`lapse_<version>-1_amd64.deb` dosyasını [sürümler sayfasından](https://github.com/canersin/Lapse/releases/latest) indir, sonra:

```bash
sudo apt install ./lapse_<version>-1_amd64.deb
```

`apt`, pakette listelenen bağımlılıkları kurar. gpu-screen-recorder Debian ve
Ubuntu depolarında yok, bu yüzden paket kendi kopyasını `/usr/lib/lapse` içine
getirir; kendin kurduğun bir gpu-screen-recorder varsa o kullanılır.

### Fedora, openSUSE, Nobara (.rpm)

`lapse-<version>-1.x86_64.rpm` dosyasını [sürümler sayfasından](https://github.com/canersin/Lapse/releases/latest) indir, sonra:

```bash
sudo dnf install ./lapse-<version>-1.x86_64.rpm
```

openSUSE'te `sudo zypper install ./lapse-<version>-1.x86_64.rpm` kullan.

Fedora'nın kendi `ffmpeg-free` paketi H.264'ü yazılımsal kodlayamadığı için
dışa aktarmalar her zaman GPU ile yapılır. Yazılımsal dışa aktarma da istersen
[RPM Fusion](https://rpmfusion.org/Configuration)'dan tam ffmpeg'e geç:
`sudo dnf swap ffmpeg-free ffmpeg --allowerasing`. Paket kendi gpu-screen-recorder'ını
`/usr/lib/lapse` içine getirir; sistemde kurulu olan varsa o kullanılır.

### Gentoo (make ile derlenir)

`lapse-<version>.ebuild` dosyasını [sürümler sayfasından](https://github.com/canersin/Lapse/releases/latest)
indir ve yerel bir overlay'e koy:

```bash
sudo mkdir -p /var/db/repos/local/media-video/lapse
sudo cp lapse-<version>.ebuild /var/db/repos/local/media-video/lapse/
cd /var/db/repos/local/media-video/lapse
sudo ebuild lapse-<version>.ebuild manifest
sudo emerge --ask media-video/lapse
```

Portage kaynağı ve Rust crate'lerini indirir, Lapse'i derler.

Henüz yerel bir overlay kurmadıysan
[Gentoo wiki'sine](https://wiki.gentoo.org/wiki/Creating_an_ebuild_repository) bak.

Ya da kurulum script'i ile derle: sürümler sayfasındaki kaynak arşivinden
(`lapse-<version>-source.tar.gz`) veya bir git clone'dan:

```bash
tar xzf lapse-<version>-source.tar.gz
cd lapse-<version>
./install.sh
```

Önce Rust, `pkg-config` ve ALSA'yı kontrol eder, eksik olanlar için `emerge`
komutunu yazdırır, Lapse'i derler ve mevcut kullanıcı için `~/.local` altına
kurar. Tüm kullanıcılar için kurmak istiyorsan kendin derle, sonra
`sudo ./install.sh --no-build` çalıştır (`/usr/local` altına kurar).
gpu-screen-recorder GURU overlay'inde var:

```bash
sudo eselect repository enable guru
sudo emaint sync -r guru
sudo emerge --ask media-video/gpu-screen-recorder
```

Bunun yerine elle `make` ile derlemek istersen (Gentoo veya başka bir sistem):

```bash
git clone https://github.com/canersin/Lapse.git
cd Lapse
make
sudo make install          # /usr/local'e kurar
```

`sudo` olmadan `make install`, sadece senin kullanıcın için `~/.local` altına
kurar. `make uninstall` kaldırır (kurulumda `sudo` kullandıysan onunla,
kullanmadıysan onunla çalıştır).

### musl sistemleri (Alpine, Void musl)

Hazır paketler glibc gerektiriyor, o yüzden musl'de Lapse kaynaktan derlenir.
Derleme araçlarını ve pencerenin ihtiyaç duyduğu kütüphaneleri kur.

Alpine:

```bash
sudo apk add cargo pkgconf alsa-lib-dev make libxkbcommon-x11 ffmpeg
```

Void musl:

```bash
sudo xbps-install cargo pkg-config alsa-lib-devel make libxkbcommon-x11 ffmpeg gpu-screen-recorder
```

Sonra derle ve mevcut kullanıcı için kur:

```bash
git clone https://github.com/canersin/Lapse.git
cd Lapse
./install.sh
```

Rust'ı dağıtımından ya da [rustup](https://rustup.rs)'tan kurabilirsin, ikisi de
çalışır. Alpine, gpu-screen-recorder paketlemiyor; [kaynağından derle](https://git.dec05eba.com/gpu-screen-recorder/about/)
veya onu da içeren Flatpak'i kullan.

### NixOS ve Nix

Kurmadan bir kez çalıştır:

```bash
nix run github:canersin/Lapse
```

Profiline kur:

```bash
nix profile install github:canersin/Lapse
```

NixOS'ta flake'i sistem yapılandırmana ekle:

```nix
{
  inputs.lapse.url = "github:canersin/Lapse";

  outputs = { nixpkgs, lapse, ... }: {
    nixosConfigurations.myhost = nixpkgs.lib.nixosSystem {
      modules = [
        ({ pkgs, ... }: {
          environment.systemPackages = [ lapse.packages.${pkgs.system}.default ];
          programs.gpu-screen-recorder.enable = true;
        })
      ];
    };
  };
}
```

`programs.gpu-screen-recorder.enable`, gpu-screen-recorder'a her seferinde şifre
sormadan ekranı yakalaması için gereken yetkiyi verir.

### Flatpak

`Lapse-<version>-x86_64.flatpak` dosyasını [sürümler sayfasından](https://github.com/canersin/Lapse/releases/latest)
indir, sonra:

```bash
flatpak install --user ./Lapse-<version>-x86_64.flatpak
flatpak run io.github.canersin.Lapse
```

gpu-screen-recorder Flatpak'in içinde geliyor, ffmpeg de runtime ile birlikte.

Bu şekilde (`--user`) kurulunca Lapse ekran paylaşımıyla kaydeder ve bir kez
ekran seçmeni ister. Ekranı pencere çıkmadan doğrudan kaydetmek için bütün
sisteme kur ve bir kez izin ver (şifreni sorar):

```bash
sudo flatpak install --system ./Lapse-<version>-x86_64.flatpak
mkdir -p ~/.local/share/gpu-screen-recorder
sudo /var/lib/flatpak/app/io.github.canersin.Lapse/current/active/files/bin/kms-server-proxy setup-gsr-ui $HOME
```

SteamOS dışındaki el konsollarında (CachyOS ya da Bazzite kurulu Legion Go, ROG
Ally) Steam'in oyun modunda kayıt henüz düzgün çalışmıyor; masaüstü modu çalışır.

2.2.1'e kadar Flatpak'in adı `com.canersin.Lapse` idi. Ayarlarını taşımak ve
eskisini kaldırmak için:

```bash
cp -rn ~/.var/app/com.canersin.Lapse/. ~/.var/app/io.github.canersin.Lapse/
flatpak uninstall com.canersin.Lapse
```

### AppImage

`Lapse-<version>-x86_64.AppImage` dosyasını [sürümler sayfasından](https://github.com/canersin/Lapse/releases/latest)
indir, sonra:

```bash
chmod +x Lapse-<version>-x86_64.AppImage
./Lapse-<version>-x86_64.AppImage
```

Kayıt servisini başlatır ve pencereyi açar. glibc 2.35 veya daha yeni olan her
dağıtımda çalışır (Ubuntu 22.04, Debian 12 ve sonrası); ffmpeg sistemde kurulu
olmalı. gpu-screen-recorder içinde gelir (sistemde kurulu olan varsa o kullanılır);
Wayland'de içindeki kopyanın ekranı doğrudan okuma izni olmadığı için şifre
sorabilir ya da Lapse ekran paylaşımı üzerinden kaydedip ekran seçmeni ister. musl sistemlerde (Alpine, Void musl) kaynaktan
derle (yukarıya bak) veya Flatpak'i kullan.

### Düz binary (her dağıtım)

`Lapse-<version>-x86_64.tar.gz` dosyasını [sürümler sayfasından](https://github.com/canersin/Lapse/releases/latest)
indir, sonra:

```bash
tar xzf Lapse-<version>-x86_64.tar.gz
cd Lapse-<version>-x86_64
./install.sh
```

Bu, Lapse'i senin kullanıcın için `~/.local/bin` altına kurar, bir menü girdisi
ve simge de ekler. Tüm kullanıcılar için `/usr/local/bin` altına kurmak için
`sudo` ile çalıştır. `~/.local/bin` yolunun `PATH` içinde olduğundan emin ol.

### Windows

`Lapse-<version>-setup.exe` dosyasını [sürümler sayfasından](https://github.com/canersin/Lapse/releases/latest)
indir ve çalıştır. Kurulum sana İngilizce mi Türkçe mi diye sorar, giriş
yaptığında Lapse'in açılmasını ayarlayabilir ve kendi ffmpeg kopyasıyla geliyor.
`Lapse-<version>-setup.exe /S` hiç soru sormadan kurar.

- Windows 10 veya 11 ve donanımsal video kodlayıcısı olan bir ekran kartı gerekir (NVIDIA, AMD veya Intel). H.264 her zaman çalışır; HEVC ve AV1 kart destekliyorsa sunulur.
- Bilgisayar seçilen kare hızına yaklaşık 10 saniye boyunca yetişemezse Lapse onu yarıya indirir (60'tan 30 FPS'e), böylece klipler akıcı kalır; bunu bir kez bildirir ve tam hızı sonra yeniden dener.
- Exe henüz imzalı değil, o yüzden SmartScreen tanınmayan bir yayıncı diye uyarı verebilir. **More info** > **Run anyway** diye tıkla.
- Kayıt sırasında ekranın etrafında sarı çerçeve çıkmaz. Windows 11'de Lapse çerçeveyi kapatır; Windows 10'da ekranı çerçeve çizmeyen Masaüstü Çoğaltma (Desktop Duplication) yöntemiyle alır. Bu yöntemin kullanılamadığı yerlerde (bazı dizüstülerde ekran öbür ekran kartına bağlıdır) Windows 10 çerçeveyi yine gösterir; çerçeve hiçbir zaman klibe girmez.
- Ayrı uygulama takibi için Windows 10 sürüm 2004 veya daha yeni gerekir. Daha eski sürümlerde tüm çıkış cihazı kaydedilir.
- Windows'ta olmayan özellikler: mikrofon gürültüsü bastırma ve [Çift GPU ile Kayıt](#çift-gpu-ile-kayıt).

Diğer programlar gibi Ayarlar > Uygulamalar'dan kaldırabilirsin. Klip ve
ayarların korunur.

### Hangisini seçmeliyim?

- Dağıtımında yukarıdaki paketlerden biri varsa (AUR, .deb, .rpm, Gentoo, Nix): onu kullan. Güncellemeler sistemdeki diğer güncellemelerle birlikte gelir.
- Alpine, Void musl ya da başka bir musl sistemi: `./install.sh` ile kaynaktan derle.
- Yalıtılmış (sandbox) çalışsın istiyorsan: Flatpak.
- Tek dosya olsun, kurulum gerekmesin istiyorsan: AppImage.
- Başka bir şey: düz binary.

## İlk açılış

Lapse'i uygulama menünden başlat ya da şu komutu çalıştır:

```bash
lapse start
```

Bu, arka plan servisini (daemon) başlatır ve pencereyi açar. İlk açılışta kısa bir kurulum ekranı dili, kaliteyi ve arabellek uzunluğunu sorar, kısayollarını gösterir. Pencereyi kapatmak kaydı durdurmaz; Lapse sistem tepsisinde çalışmaya devam eder. Tepsi menüsünde **Lapse'i göster**, **Replay'i şimdi kaydet**, **Kaydı başlat / durdur**, **Klip klasörünü aç** ve **Lapse'ten çık** var.

Wayland'de GNOME ve KDE, Lapse'in global kısayolları kullanıp kullanamayacağını bir kez sorar. Kabul et; etmezsen tuşlar sadece Lapse penceresi öndeyken çalışır.

Lapse, oturum açtığında kendiliğinden başlar. Bu davranışı Ayarlar > Otomatik Başlatma altından kapatabilirsin.

Kenar çubuğunun sağ kenarını sürükleyerek daha geniş ya da daha dar yapabilirsin. Sol üstteki düğme onu ikonlara indirir ve geri açar; kenarı neredeyse kapanana kadar sürüklemek de aynısını yapar. Lapse genişliği hatırlar.

## Klavye kısayolları

### Kayıt (global, oyunların içinde de çalışır)

| Kısayol | İşlem |
|---|---|
| `F10` | Replay arabelleğini klip olarak kaydeder |
| `F9` | Manuel kaydı başlatır veya durdurur. Durunca, açıksa replay arabelleği yeniden açılır |
| `Shift+F10` | Sadece son 30 saniyeyi kaydeder (uzunluk değiştirilebilir) |
| `Ctrl+F10` | Kaydedilen ekranın ekran görüntüsünü alır (PNG) |
| `Shift+F9` | Bu anı işaretler; işaret, kaydedilen klipte zaman çizelgesinde görünür |

Hepsini Ayarlar > Kısayollar altından değiştirebilirsin. **Tuşu değiştir**'e tıkla, sonra yeni tuş kombinasyonuna bas. `Ctrl`, `Alt`, `Shift` ve `Super` herhangi bir tuşla birleştirilebilir. Son üç kısayol, **Ek kısayollar** ile birlikte kapatılabilir. `Pause` ve `Scroll Lock` tuşlarına orada basılamıyor; Lapse tuş beklerken çıkan düğmelerden seçebilirsin.

**Çift basış**: Ayarlar > Gelişmiş > Kısayollar altında **Çift basış**'ı aç, sonra bir kısayolun yanındaki **×2**'ye tıklarsan o kısayol, tuşa hızlıca iki kez basınca çalışır. Böylece bir tuş iki iş yapabilir; örneğin `Pause` son 30 saniyeyi, iki kez `Pause` bütün replay'i kaydeder. Tuşun tek basışı da bir iş yapıyorsa, o iş ikinci bir basış gelir mi diye saniyenin üçte biri kadar bekler. Oyunların kullanmadığı bir tuş seç: Lapse klavyeyi doğrudan okuduğunda iki basış da oyuna gider. Komut satırından: `lapse bind save Double+Pause`.

Bir oyun kumandasıyla da replay kaydedebilirsin (varsayılan: **Select + R3** basılı tut). Ayarlar > Kısayollar > Oyun kumandası altından aç. Kumandayı okutmak için kullanıcı hesabının `input` grubunda olması gerekiyor:

```bash
sudo usermod -aG input $USER
```

Sonra oturumu kapatıp tekrar gir.

### Sway, Hyprland ve diğer Wayland masaüstlerinde kısayollar

X11 masaüstlerinde (XFCE, Cinnamon, MATE...) kısayollar her yerde çalışır. KDE Plasma ve GNOME 48+ Lapse'in bunları kullanıp kullanamayacağını bir kez sorar. O soruyu reddettiysen tuşları kendin ayarla: Sistem Ayarları > Klavye > Kısayollar > Lapse (KDE) veya Ayarlar > Klavye > Klavye Kısayolları (GNOME). KDE izin vermediyse Lapse'in Kısayollar ayarlarında bir düğmeyle birlikte bir not çıkar.

Sway, Hyprland, niri, river ve benzeri masaüstleri kısayolları uygulamalara iletmez. Oralarda Lapse, `/dev/input`'u okuyabiliyorsa **Klavyeyi doğrudan oku** özelliğini kendiliğinden açar; tuşları sadece kısayollarınla karşılaştırır ve hiçbir şey kaydetmez. Okuyamıyorsa yukarıdaki gibi kendini `input` grubuna ekle, sonra oturumu kapatıp gir. Yapmazsan kısayollar, bir oyun (X11/Proton penceresi) veya Lapse'in kendisi öndeyken yine de çalışır.

Masaüstünün kendi yapılandırma dosyasında tuşları Lapse komutlarına da bağlayabilirsin; örnekler için [Komut satırı](#komut-satırı) bölümüne bak.

### Pencere tuşları

| Kısayol | İşlem |
|---|---|
| `Ctrl` ile `+` / `-` ya da `Ctrl` ile fare tekerleği | Penceredeki her şeyi büyütür veya küçültür |
| `Ctrl+0` | %100'e döner |

### Klip düzenleyici tuşları

| Tuş | İşlem |
|---|---|
| `Space` or `K` | Oynat / duraklat |
| `Left` / `Right` | 5 saniye geri / ileri (`Shift` ile: 1 saniye) |
| `J` / `L` | 10 saniye geri / ileri |
| `,` / `.` | Önceki / sonraki kare |
| `Up` / `Down` | Ses |
| `M` | Sessize al |
| `0` to `9` | Klibin %0'ı ile %90'ı arasında atla |
| `Home` / `End` | Başa / sona atla |
| `I` / `O` (or `[` / `]`) | Seçimin başlangıcını / bitişini ayarla |
| Farenin geri / ileri tuşları | Düzenleyiciden çık ya da önceki / sonraki sayfaya git |
| `Ctrl+Z` / `Ctrl+Y` | Geri / ileri al (`Ctrl+Shift+Z` de ileri alır) |
| `Delete` | Seçili metni, çıkartmayı veya katmanı kaldır (ya da köşesindeki kırmızı çöp kutusu düğmesi veya sağ tık > Sil) |
| `Ctrl+V` | Kopyalanan bir resim, video veya ses dosyası ekle |
| `F` or double-click | Tam ekran (`Esc` çıkarır) |

## Komut satırı

Her komut çalışan arka plan servisine bağlanır. Önce `lapse start` ile başlat.

| Komut | Ne yapar |
|---|---|
| `lapse start` | Arka plan servisini başlatır ve pencereyi açar |
| `lapse start --no-gui` | Sadece arka plan servisini başlatır |
| `lapse stop` | Replay arabelleğini veya kaydı durdurur (arka plan servisi çalışmaya devam eder) |
| `lapse replay` | Replay arabelleğini yeniden başlatır |
| `lapse record` | Normal bir kayıt başlatır |
| `lapse gui` | Pencereyi açar (açıksa öne getirir) |
| `lapse clip` | Replay arabelleğini kaydeder (`F10` ile aynı) |
| `lapse save-last [seconds]` | Sadece son saniyeleri kaydeder, örneğin `lapse save-last 30` |
| `lapse screenshot` | Kaydedilen ekranın PNG'sini kaydeder |
| `lapse mark` | Bu anı bir sonraki kaydedilecek klip için işaretler |
| `lapse status` | Arka plan servisinin çalışıp çalışmadığını, neyi kaydettiğini ve varsa paylaşım linkini gösterir |
| `lapse clips` | Kaydedilen klipleri listeler (`--json` scriptler için) |
| `lapse info <clip>` | Süre, boyut ve ses kanallarını JSON olarak verir |
| `lapse rename <clip> <name>` | Bir klibi yeniden adlandırır |
| `lapse delete <clip>` | Bir klibi siler |
| `lapse favorite <clip>` | Bir klibi favorilere ekler |
| `lapse export <clip> <s> <e> [fast\|precise\|discord\|web]` | Bir klibi `<s>` saniyeden `<e>` saniyeye kadar keser. Seçenekler: `--crop 9:16\|1:1\|16:9`, `--text T`, `--text-pos top\|middle\|bottom`, `--volume TRACK=0..2`, `--normalize`, `--speed 0.5..4`, `--cut FROM-TO` (tekrarlanabilir), `--blur light\|strong` |
| `lapse frame <clip> <s> [width]` | Klibin `<s>` saniyesindeki tek bir JPEG karesini kaydeder |
| `lapse preview <clip>` | Hızlı oynatma için küçük bir kopya oluşturur |
| `lapse upload <clip> [<s> <e>] [options]` | catbox.moe'ye (veya kendi yükleyicine) yükler ve linki verir |
| `lapse discord <clip> [<s> <e>] [options]` | Ayarlardaki Discord webhook'una bir klip gönderir |
| `lapse streamable <clip> [<s> <e>] [options]` | Streamable'a yükler ve linki verir |
| `lapse shrink [--dry-run]` | Belirlenen günden eski klipleri şimdi küçültür (veya sadece listeler) |
| `lapse share [clip]` | Bir klip için herkese açık link alır (verilmezse en yeniyi) |
| `lapse reload` | Arka plan servisinin yapılandırma dosyasını yeniden okumasını sağlar |
| `lapse config` | Yapılandırma dosyasını ve yolunu yazdırır |
| `lapse open-config` | Yapılandırma dosyasını `$EDITOR` ile açar |
| `lapse list-keys` | Kısayollarda kullanılabilecek tuş adlarını listeler |
| `lapse hotkeys` | Kısayolları gösterir |
| `lapse bind <save\|record\|short\|screenshot\|marker> <key>` | Bir kısayolu değiştirir, örneğin fare yan tuşu için `lapse bind save Mouse4`, çift basış için `lapse bind save Double+Pause`, veya temizlemek için `none` |
| `lapse state` | Kaydedici durumunu ve ana ayarları JSON olarak verir |
| `lapse set <setting> <value>` | Bu ayarlardan birini değiştirir (`replay_seconds`, `preset`, `mic`, ...) |
| `lapse doctor` | GPU, ses, init sistemi ve araçları kontrol eder, eksik olanları yazar |
| `lapse gpus` | Ekran kartlarını ve çift GPU kurulumunu gösterir |
| `lapse run -- <command>` | Bir oyunu oyun GPU'sunda başlatır ([Çift GPU ile Kayıt](#çift-gpu-ile-kayıt) bölümüne bak) |
| `lapse uninstall` | Otomatik Başlatma kaydını kaldırır (klipleri ve ayarları korur) |
| `lapse help` | Bu listeyi gösterir |

Komutlar, Lapse'i bir pencere yöneticisine bağlamayı kolaylaştırır. Örneğin Hyprland'de:

```
bind = , F10, exec, lapse clip
bind = SHIFT, F10, exec, lapse save-last 30
```

ya da Sway'de:

```
bindsym F10 exec lapse clip
```

## Ayarlar

Ayarların iki görünümü var. **Basit** çoğu kişinin ihtiyacı olanları gösterir: kalite, replay süresi, ne kaydedileceği (her şey ya da sadece oyunlar), mikrofon, klip klasörü, oturum açınca başlatma, ana kısayollar, otomatik klipler, klip kaydedilince ne olacağı ve dil. **Gelişmiş**'te her şey var, aşağıdaki sekmelerde toplanmış. Gelişmiş'teki bir kartta bir şeyi değiştirirsen o kart Basit sayfada da görünür; altındaki **Basit'ten kaldır** onu oradan çıkarır. Değişiklikler sen durduktan kısa bir süre sonra kendiliğinden kaydedilip uygulanır.

### Kayıt

- **Hızlı kalite**: Light, Balanced, High, Ultra veya Custom. Her biri kodek kalitesini, bitrate'i ve kare hızını birlikte ayarlar; arabelleğin ne kadar bellek kullanacağını gösterir.
- **Replay arabelleği depolama**: RAM en hızlısı. Disk bellek tasarrufu sağlar, uzun veya 4K arabellekler işe yarar.
- **HDR**: 10-bit HEVC veya AV1 kaydet. Monitöründe HDR açıkken kullanışlı; HDR klipler normal ekranlarda ve çoğu sitede soluk görünür.
- **Ekran kartı**: hangi GPU kayıt yapıp kodekler. **Otomatik**, monitörünün bağlı olduğu kartı kullanır.
- **Video kodeği**: AV1 boyuta göre en iyi kaliteyi verir, HEVC yaygın destekli, H.264 her yerde oynar.
- **Kalite ve bitrate**: sabit bitrate profili veya sabit kalite.
- **Maksimum bitrate**: kodek bunun üstüne çıkmaz. Sakin sahnelerde daha az kullanır, bu yüzden klipler genelde daha küçük olur.
- **Arabellek süresi**: replay arabelleğinin kaç saniyeyi tutacağı (3600'e kadar).
- **Kare hızı**: 500 FPS'e kadar.
- **Monitör**: hangi ekranın kaydedileceği. **Otomatik** odaklanmış ekranı takip eder.
- **Gelişmiş**: [Çift GPU ile Kayıt](#çift-gpu-ile-kayıt). Çoğu sistemde gerekmez.
- **Bir klip kaydedildiğinde**:
  - **Ses çal**: kısa bir deklanşör sesi. **Dosya seç...** kendi sesini seçer (ogg, wav, mp3 veya flac, 4 saniyeden sonrası kesilir); **Sıfırla** deklanşöre döner. Windows'ta bu açıkken bildirim kendi sesini çalmaz, böylece iki değil tek ses duyarsın.
  - **Bildirim göster**: klip adını **Aç** ve **Kırp** düğmeleriyle gösterir.
  - **Kaydettikten sonra arabelleği temizle**: kapalıysa arka arkaya yapılan iki kayıt aynı görüntüyü paylaşır; açıkken her klip sadece son kayıttan sonra olanları içerir.

### Oyunlar

- **Ne kaydedilsin**: **Masaüstü** arabelleği sürekli açık tutar. **Sadece oyun** bir oyun açılınca başlar, masaüstünde durur.
- **Oyunların**: Lapse'in tanımadığı oyunları ekle. **Detect by**, oyunun proses adı, komut satırı veya pencere başlığındaki herhangi bir kelime olabilir. Her oyunun kendi kare hızı ve bitrate'i olabilir (0, Kayıt ayarlarını kullanmak demektir).
- **Otomatik klip**: [Otomatik klip](#otomatik-klip) bölümüne bak.

### Ses

- **Masaüstü çıkışı**: sesi kaydedilecek cihaz.
- **Mikrofon**: giriş cihazı veya None.
- **Gürültü bastırma** (Linux): mikrofonundan klavye, fan ve arka plan gürültüsünü RNNoise ile temizler. Lapse "Virtual-Microphone" adında bir mikrofon ekler; Discord'da ve oyunlarda da bunu seç ya da **Varsayılan mikrofon olarak kullan**'u aç, böylece her uygulama temizlenmiş sesi duyar.
- **Mikrofon gücü**: sesini kliplerde yükseltir; bozmasın diye yumuşak bir limitör var.
- **Ayrı kanallar**: masaüstü sesi ve mikrofon iki ayrı ses kanalı olur, böylece sonra sesini sessize alabilirsin. Birden fazla kanal olunca ilk kanal hepsinin karışımıdır; böylece yalnızca ilk kanalı çalan video oynatıcılar, tarayıcılar ve Discord her sesi duyar. Lapse'in düzenleyicisi ayrı kanallarla çalışır. Kanalların adları videonun içine yazılır; oynatıcılar bunları gösterir ve kliplerinin yanında fazladan dosya durmaz.
- **Ayrı uygulama sesi**: seçtiğin uygulamalar (örneğin oyun, Discord ve Spotify) kendi kanalını alır, böylece düzenleyicide birini sessize alabilir veya kısabilirsin. **Uygulamaları otomatik bul** ses çalan uygulamalara kendi kanalını verir: arabellek başlarken çalanlar ve en son duyulanlar, daha fazlası çalmıyorsa toplam altı uygulama. Başka bir uygulama bir sonraki kayda kadar masaüstü kanalında kalır, sonra kendi kanalını alır. Yeni klipler için geçerli.
- **Asla kaydetme**: sesi hiçbir kanala konmayan uygulamalar.
- **Ses senkronu**: kliplerinde ses görüntüden önce ya da sonra geliyorsa buradan kaydır (milisaniye cinsinden). **Son klipten ölç** yüksek sesleri ekrandaki ani değişimlerle karşılaştırıp bir değer önerir; silah sesleri veya patlamalarda en iyi sonucu verir.

### Kısayollar

- [Klavye kısayolları](#klavye-kısayolları) altında listelenen kayıt kısayolları ve **Son saniyeleri kaydet**'in kullandığı süre.
- **Klip klasörü**: kliplerin kaydedildiği yer; her oyunun kendi klasörü olur, oyun açık değilken kaydedilenler Desktop klasörüne gider. Varsayılan: `~/Videos/Lapse`.
- **Oyun kumandası**: açma/kapama ve hangi tuş kombinasyonunun kaydedeceği.
- **Kısayol sistemi**: **Otomatik**, mümkünse Wayland portalını, değilse X11'i kullanır. Kısayollar çalışmazsa birini zorla.
- **Klavyeyi doğrudan oku**: kısayolları hiç iletmeyen masaüstleri için ([Sway, Hyprland ve diğer Wayland masaüstlerinde kısayollar](#sway-hyprland-ve-diğer-wayland-masaüstlerinde-kısayollar) bölümüne bak).
- **Sesle Tetikleme**: [Sesle Tetikleme](#sesle-tetikleme) bölümüne bak.

### Servisler

- **Girişte başlat**: Lapse'i masaüstünün otomatik başlatmasından (`~/.config/autostart/lapse.desktop`) oturum içinde başlatır, böylece ekrana ulaşabilir. Otomatik başlatma kayıtlarını çalıştırmayan pencere yöneticilerinin (Hyprland, sway) yapılandırmalarına `exec lapse --daemon` eklemesi gerekir.
- **Depolama sınırı**: klasör bir boyutu geçince en eski klipleri siler. Varsayılan olarak kapalı. Yıldızlı klipler asla silinmez.
- **Discord**:
  - **Profilimde göster**: bir oyun açıkken Discord durumun "Counter-Strike 2 with Lapse" olur, oyunun kapağı ve Lapse logosuyla birlikte. Varsayılan olarak kapalı. [Discord durumu](#discord-durumu) bölümüne bak.
  - **Webhook bağlantısı**: **Discord'a gönder** tarafından kullanılır. Sadece senin yapılandırma dosyanda saklanır.
- **Streamable**: **Streamable'a yükle** için Streamable e-postan ve şifren. **Kontrol Et** bunları test eder. `~/.config/lapse/streamable.json` dosyasında saklanır, sadece sen okuyabilirsin. Google veya Facebook ile kaydolduysan Streamable şifren yok; streamable.com'daki "Forgot password" ile bir tane belirle ya da **Tarayıcıda yükle**'ı kullan.

### Görünüm

- **Dil**: İngilizce veya Türkçe.
- Pencere için **renk paleti** veya **Kendi rengin**: herhangi bir renk seç, tema ondan oluşturulur, her zaman okunabilir kalır.
- **Duvar kâğıdı rengi**: tema duvar kâğıdının ana renginden oluşturulur ve duvar kâğıdı değişince o da değişir. KDE, GNOME (Budgie, Pantheon da), Cinnamon, MATE, XFCE, LXQt, LXDE, COSMIC, Windows ile pywal, swww/awww, swaybg, hyprpaper, wpaperd, nitrogen ve feh kullananlarda bulunur. Slayt gösterileri ve video duvar kâğıtları izlenmez. Duvar kâğıdı bulunamazsa **Resim seç…** ile seçtiğin bir resim kullanılır.
- **Sistem vurgu rengi**: tema masaüstünün vurgu rengini izler (masaüstü portalı, KDE, qt6ct/qt5ct, gtk.css, GNOME, Windows) ve o değişince o da değişir.
- **Yeni arayüz (beta)**: kartlı ana sayfa ve panellerden oluşan klip düzenleyici. Ana sayfada **Düzenle** ile kartları sürükleyebilirsin: bir kartı başka bir kartın sol ya da sağ kenarına bırakırsan aynı satıra geçerler (en fazla üç), üstüne ya da altına bırakırsan kendi satırına geçer. Düzenleyicide bir panelin sekmesini sürükleyerek taşıyabilir, yan yana koyabilir veya sekme olarak üst üste koyabilirsin. **Menü konumu** menüyü pencerenin herhangi bir kenarına koyar.
- **Yay animasyonları** ve ne kadar **Zıplasın**.
- **Düzenleyici kapandıktan sonra oynamaya devam etsin**: oynayan bir klip Lapse'te **Bir köşede**, kendi **Bir pencerede** oynamaya devam eder ya da **Kapalı** olur.

### Güncellemeler

- **Açılışta kontrol et**: pencere açıldığında yeni bir sürüm olup olmadığına bak.
- **Güncellemeleri kontrol et**: hemen kontrol et.

Yeni bir sürüm çıkınca ana sayfada bir şerit görünür. **Bu sürümü atla** şeridi bir sonraki sürüme kadar gizler.

### Gelişmiş

- **Paylaşım ve gizlilik**: Cloudflare başarısız olduğunda Lapse'in üçüncü taraf SSH tünellerine (localhost.run, serveo.net) düşüp düşmeyeceği.
- **Tanılama ve loglar**: arka plan servisi, kaydedici ve pencere loglarını aç, ve **Hata bildir** ([Sorun bildirme](#sorun-bildirimi) bölümüne bak).

## Klip düzenleyici

Açmak için kütüphanede bir klibe tıkla. Seçim, kesimler, videolar, efektler, metin ve medya, kırpma, kapak gibi düzenlemeler yapılandırma klasöründe saklanır ve klibi tekrar açtığında geri gelir.

Yeni arayüz (beta), düzenleyicinin önizlemesini, zaman çizelgesini ve dışa aktarmayı sekmelerinden sürükleyip bölebileceğin ve üst üste yığılabileceğin panellere dönüştürür. Yerleşim kaydedilir.

**Ctrl+Z** geri alır, **Ctrl+Y** yineler; her biten düzenleme bir adımdır. Ok tuşları ileri/geri atlar, Shift ile 1 saniye atlar. **Ctrl+V** ile bir dosya yapıştırmak veya pencereye bir dosya bırakmak onu ekler: videolar oynatma imlecinin olduğu yere, resimler üste, sesler alta girer.

### Kesme ve zamanlama

Zaman çizelgesi bir film şerididir; alt kısmında klibin ses seviyesi görünür. Tutamaçları sürükleyerek bir bölüm seç, bir kesim kenarını sürükleyerek değiştir. **Öne çıkan anları bul** en sesli anları işaretler. Otomatik klip açıkken Counter-Strike 2 ve Dota 2'de her kill için bir işaret çıkar; **Sadece öldürmeleri bırak** her kill'den 4 saniye önce ve 2 saniye sonrası dışında her şeyi keser. **Sadece işaretlerimin çevresini bırak** aynısını kendi işaretlerin için yapar.

Efektler paneli, kesimleri ve videoları klip sırasına göre, sonra hızı, sonra geçişleri listeler. Sıkıcı bir bölümü kesmek için başlangıcına git, **Kesimi burada başlat**'a bas, sonra bitişine git. **Yerine video koy**, tam kesimin uzunluğu kadar bir video oynatır; sesi klip veya video olabilir. **Tüm klibin hızı** klibin tamamını değiştirir; **Bir anı ağır çekim yap** ise yalnızca bastığın yerle bitirdiğin yer arasını yavaşlatır ve **Yumuşak giriş ve çıkış** kullanabilir. **Dondur ve geri sar**, oynatma imlecinde görüntüyü bir an durdurur ya da son saniyeleri geri oynatır. **Yumuşak geçiş**, bölümlerin birleştiği yere siyaha kısa bir geçiş koyar. Fare tekerleği zaman çizelgesini imlecin etrafında yakınlaştırır, Shift + tekerlek kaydırır.

**Başlangıç ve bitiş**, görüntüyü ve sesi siyahtan açar ve siyaha karartır. **Hareket bulanıklığı** kareleri birbirine karıştırır. **Daha fazla** altında parlaklık, kontrast ve doygunluk ayarları var. **Sonucu önizle**, hızlı bir kopya oluşturup oynatır.

### Görüntü

**Kırp**, görüntünün sadece bir kısmını bırakır. **Bir alanı gizle**, videonun üzerinde taşıyıp boyutlandıracağın bir dikdörtgeni bulanıklaştırır. **Kapak yap**, oynatma imlecindeki kareyi klibin kütüphanedeki resmi yapar. **Kareyi kaydet**, o kareyi klibin yanına PNG olarak kaydeder.

### Ses

Ses panelinde her kanalda bir satır var (masaüstü, mikrofon, her uygulama kendi kanalında) ya da dar bir pencerede yan yana sürgüler. **Ses seviyesini eşitle**, sesleri normalize eder; böylece her klip yaklaşık aynı seviyede olur. **Mikrofon gürültüsünü temizle**, kaydedilen klipteki mikrofondan gelen uğultuyu ve klavye sesini kaldırır. Eklediğin seslerde **Otomatik ses** var: onlar çalarken oyun sesi %35'e düşer, mikrofon bir konuşma duyunca onlar düşer.

### Metin, çıkartmalar ve medya

**Metin Ekle**, **Resim Ekle**, **Video Ekle** ve **Ses Ekle**, klipte kendi başlangıç, bitiş, konum, boyut ve saydamlık değerlerine sahip bir katman ekler. Çıkartmalar (ok, daire, çarpı, kalp, yıldız, ünlem ve dört renkte altı emoji) resim olarak eklenir. Bir giriş veya çıkış kartı, adın ve/veya logon, klipten 2 saniye önce ve/veya sonra koyulabilir.

### Dışa aktarma

| Hazır ayar | Sonuç |
|---|---|
| Hızlı | Kayıpsız akış kopyalama. Anında biter ama kesim en fazla yaklaşık 2 saniye şaşırabilir (en yakın kare anahtarına göre). |
| Hassas | Yeniden kodlanır, kesim tam kareye oturur. |
| Discord | Discord'un 10 MB sınırına sığması için yeniden kodlanır. |
| TikTok & Shorts | Shorts, Reels ve TikTok için 9:16 formatı. Sığması için kırpılır ya da ortada bulanık bir kopya üzerinde tüm görüntüyü tutan **Bulanık arka plan** kullanılır. Bu formatta düzenlenen klip yine bu formatta açılır; başka bir format seçince 9:16 çerçeve kalkar. |
| GIF | Hareketli GIF, ses yok. |
| MP3 | Sadece ses. |

**Klibi kaydet**, seçimi dışa aktarır. **Paylaş**, dosyayı panoya kopyalayıp Discord'a yapıştırman için bırakır, catbox.moe'a ya da kendi yükleyicine yükleyip linki kopyalar, Discord veya Streamable'a gönderir ya da dosya yolunu kopyalar.

Bir klip oynatılırken düzenleyiciyi kapatsan bile çalmaya devam eder; Lapse'in bir köşesinde ya da kendi penceresinde (Ayarlar) oynatma/duraklatma, düzenleyicide açma ve kapatma düğmeleriyle.

## Paylaşma

Bir klipte **Paylaş** üç yol sunar:

- **Herkese açık link (Cloudflare proxy)**: Lapse klipe bilgisayarından servis eder ve ona bir Cloudflare tüneli açar. Lapse çalıştığı sürece linke sahip herkes izleyebilir; hiçbir şey bir sunucuya yüklenmez. Bu, Cloudflare'in `cloudflared` aracını kullanır. Kurulu değilse Lapse ilk paylaşımda GitHub'dan resmi sürümü indirir (yaklaşık 40 MB), yayımlanan SHA-256 değeriyle doğrular ve `~/.local/share/lapse/bin` içinde saklar. Paket yöneticinle kurulmuş bir kopya varsa o kullanılır.
- **Discord'a gönder**: klipe webhook'unun bulunduğu kanala yükler. 10 MB üzerindeki klipler önce Discord hazır ayarıyla küçültilir. Bir webhook tanımlıysa herkese açık linkler oraya da gönderilir.
- **Streamable'a yükle**: klipe Streamable hesabına yükler ve linki kopyalar. 250 MB üzerindeki klipler önce küçültülür. Streamable en fazla 10 dakikalık klipleri kabul eder; daha uzunlarsa önce kırp.

Küçültülmüş kopyalar geçici bir klasörde oluşturulur ve gönderimden sonra silinir; yani paylaşmak klip klasörüne hiç dosya eklemez. Bir kopya saklamak istiyorsan düzenleyicide **Klibi kaydet**'i kullan.

Discord'da webhook oluşturmak için: Kanal ayarları > Entegrasyonlar > Webhooks > Yeni Webhook > Webhook URL'sini kopyala. Ayarlar > Servisler > Discord altında yapıştır.

## Sesle Tetikleme

Örneğin "klibi kaydet" diyerek bir klip kaydet. Ayarlar > Kısayollar > Sesle Tetikleme > **Ayarla**, kelimeni birkaç kez söylemeni ister ve sonra denemene izin verir. **Hassasiyet**, eşleşmenin ne kadar net olması gerektiğini belirler. Kelime bilgisayarında eşleştirilir; hiçbir ses cihazdan çıkmaz.

`lapse voice-test 15` 15 saniye boyunca dinler ve mikrofon seviyesini ve her eşleşmeyi yazdırır; tetikleyici tepki vermediğinde işe yarar.

## Discord durumu

Ayarlar > Servisler > Discord > **Profilimde göster** açıkken, Lapse
bilgisayarındaki Discord uygulamasına hangi oyunu oynadığını söyler:

- Durum satırında ve üye listesinde "Counter-Strike 2 with Lapse" yazar.
- Profil kartında oyunun kapağı görünür, köşesinde Lapse logosu olur; ne kadar süredir oynadığını ve bu oyunda kaç klip kaydettiğini gösterir.
- Lapse GitHub sayfasını açan bir **Get Lapse** düğmesi var, aynı ayardan kapatılabilir.
- Açık bir oyun yokken hiçbir şey gösterilmez.

Bu, bilgisayarındaki Discord'un yerel bağlantısı üzerinden çalışır; Lapse tarafında hesap ya da token devreye girmez. Discord uygulamasının (native, Flatpak, Snap ya da Vesktop) açık olması gerekir. Kapağı bulmak için Lapse oyunun adını Steam'de, Discord'un herkese açık oyun listesinde (bir hafta saklanır) ve Lutris'te arar; başka bir şey gönderilmez.

## Otomatik klip

Lapse, **Counter-Strike 2**, **Dota 2** ve **League of Legends**'ta kendisi klip kaydedebilir. Valve oyunlarında Game State Integration kullanır; Valve'ın turnuva overlay'leri ve araçları için sağladığı resmi arayüz: oyun durumunu Lapse'e gönderir. League of Legends'ta ise oyunun resmi Live Client Data API'sini senin bilgisayarında okur. Hiçbir oyuna enjeksiyon yapılmaz.

1. Ayarlar > Oyunlar > Otomatik klip'e git ve oyunu aç.
2. **Bağla**'ya tıkla. Lapse oyun klasörüne küçük bir yapılandırma dosyası yazar.
3. Oyun açıksa yeniden başlat.

Dota 2 için ayrıca `-gamestateintegration` başlatma seçeneği gerekir
(Steam > Dota 2 > Özellikler > Başlatma seçenekleri).

Kart **Receiving live data** gösterdiğinde klipler kendiliğinden kaydedilir:

- **Counter-Strike 2**: seçtiğin kill sayısına (2, 3, 4 veya Ace) ulaştığın turun ardından. Klip, sonraki tur başlayana kadar sürer, yani turun sonu da klipte olur ve son kill'den 8 saniyeden önce bitmez. Tur sonuçlandıktan sonraki kill'ler (exit frag) işaretlenir ama yeni klip başlatmaz.
- **Dota 2**: bir multi-kill'den sonra (Double, Triple, Ultra ya da Rampage). Klip, dövüş bitene kadar sürer.
- **League of Legends**: bir multi-kill'den sonra (Double'dan Penta'ya). League'de **Bağla** gerekmez; maç başladığında kart **Receiving live data** gösterir.

**İlk kill'den önce** ayarı, her oyunda ne kadar hazırlık kısmının tutulacağını belirler
(5-30 saniye). Klipler haritaya veya kahramana ve kill sayısına göre adlandırılır,
örneğin `dust2_3K` ya da `axe_Triple_Kill`.

## Çift GPU ile kayıt

gpu-screen-recorder her zaman monitörünün takılı olduğu kartta görüntü yakalar ve kodlar. Oynarken bir karta, kaydederken başka bir karta kaydetmek istiyorsan:

1. Monitörünü kaydetmesi gereken karta tak (kodlayıcı GPU).
2. Ayarlar > Kayıt > Gelişmiş'te **Çift GPU ile Kayıt**'ı aç ve oyun GPU'su ile kodlayıcı GPU'yu seç.
3. Oyunları oyun GPU'sunda başlat. Steam'de oyunun başlatma seçeneklerini şöyle ayarla:

   ```
   lapse run -- %command%
   ```

   Bu, oyun için `DRI_PRIME` ve `MESA_VK_DEVICE_SELECT` ayarlar. Kareler PCIe (PRIME) üzerinden kodlayıcı GPU'ya gider.

Kurulumu kontrol etmek için `lapse gpus` çalıştır.

## Nasıl çalışır

Lapse, iki görevi olan tek bir programdır.

**Arka plan servisi** (`lapse --daemon`, `lapse start` ile başlar) arka planda çalışır:

- gpu-screen-recorder'ı replay modunda başlatır; son N saniyelik kodlanmış videoyu RAM'de ya da diskte tutar. Sen kaydedene kadar hiçbir şey dosya olarak yazılmaz.
- Kısayolları dinler: Wayland GlobalShortcuts portalı, X11 key grab'leri ve `/dev/input` üzerinden oyun kumandaları.
- Sen kaydettiğinde gpu-screen-recorder'a bir sinyal gönderir, o da arabelleği dosyaya yazar. Lapse sonra tam istediğin uzunluğa kırpır, ses senkronu kaymasını uygular, adını değiştirir, oyunun klasörüne taşır, bir küçük resim oluşturur, sesi çalar ve bildirimi gösterir.
- Çalışan süreçleri ve Steam'i izleyip hangi oyunun açık olduğunu bilir; gpu-screen-recorder beklenmedik şekilde durursa yeniden başlatır.
- Otomatik klipler için yerel bir portta Game State Integration verisi sunar.
- Tepsideki simge burada yaşar. Sembolik bir simgesi olan StatusNotifierItem olduğu için panel onu diğer tepsi simgeleri gibi kendi renklerinde çizer.

**Pencere** (`lapse gui`) servisle Unix soket üzerinden konuşan ayrı bir süreçtir
(`$XDG_RUNTIME_DIR/lapse.sock`). Onu kapatmak kaydı asla durdurmaz. Aynı anda bir pencere açık olur; tekrar başlatırsan açık olan öne gelir.

Kırpma ve dışa aktarmalar `ffmpeg` çalıştırır. Hızlı dışa aktarma video akışını yeniden kodlamadan kopyalar; bu yüzden anında biter ve kalite kaybı olmaz.

## Dosyalar ve klasörler

| Yol | İçindekiler |
|---|---|
| `~/Videos/Lapse/` | Klipler, oyun başına bir klasörde (değiştirilebilir) |
| `~/Videos/Lapse/.thumbnails/` | Küçük resimler ve işaretler |
| `~/.config/lapse/config.toml` | Ayarlar |
| `~/.local/state/lapse/daemon.log` | Arka plan servisinin ne yaptığını gösterir |
| `~/.local/state/lapse/recorder.log` | gpu-screen-recorder çıktısı, kayıt başarısız olduğunda işe yarar |
| `~/.local/state/lapse/gui.log` | Çöküşler dahil penceredeki hatalar |
| `~/.local/state/lapse/lapse-report.txt` | **Hata bildir** ile ya da `lapse report` ile yapılan son rapor |
| `$XDG_RUNTIME_DIR/lapse.sock` | Pencere, CLI ve arka plan servisi arasındaki soket |

Yapılandırma dosyasını elle düzenleyebilirsin. Sonra `lapse reload` çalıştır.
Okunamazsa pencere hatalı satırı gösteren kırmızı bir uyarı gösterir ve Lapse
düzeltene kadar varsayılanları kullanır.

Windows'ta ayarlar `%APPDATA%\lapse\lapse\config\` içinde, loglar ve
rapor `%LOCALAPPDATA%\lapse\lapse\data\` içindedir. Flatpak bunları
`~/.var/app/io.github.canersin.Lapse/` altında tutar.

## Sorun giderme

Şu ile başla:

```bash
lapse doctor
```

Ekran kartını, ses cihazlarını, init sistemini ve gerekli araçları kontrol eder,
eksik olanı söyler.

- **Hiçbir şey kaydedilmiyor**: `~/.local/state/lapse/recorder.log` dosyasına bak (Ayarlar > Gelişmiş > **Log'u Aç**). `gpu-screen-recorder`'ın kurulu olduğunu ve kartında çalışabildiğini kontrol et.
- **Wayland'de oyunlarda kısayollar çalışmıyor**: portal iznini reddetmiş olabilirsin. Masaüstünün kısayol ayarlarından Lapse'e izin ver ya da compositor'ında `lapse clip`'i bağla ([Komut satırı](#komut-satırı) bölümüne bak).
- **Hyprland, Sway veya diğer wlroots compositor'larında kısayollar çalışmıyor**: çoğu kurulumda GlobalShortcuts portalı yok. CLI komutlarını compositor yapılandırmasına bağla.
- **Kliplerdeki ses erken ya da geç**: Ayarlar > Ses > Ses senkronu.
- **Oyun kumandası kısayolu çalışmıyor**: kullanıcın `input` grubunda olmalı ([Klavye kısayolları](#klavye-kısayolları) bölümüne bak).
- **Otomatik klipler çalışmıyor**: kart **Receiving live data** yazmalı. **Bağla**'dan sonra oyunu yeniden başlat; Dota 2'de ayrıca `-gamestateintegration` gerekir.
- **Başka bir şey**: [bildir](#sorun-bildirimi). Raporda ihtiyacımız olan loglar var.

## Kaldırma

Önce otomatik başlatma girdisini kaldır:

```bash
lapse uninstall
```

Sonra programı kurduğun yöntemle kaldır:

| Nasıl kuruldu | Nasıl kaldırılır |
|---|---|
| AUR | `yay -R lapse-git` ya da `yay -R lapse-bin` |
| .deb | `sudo apt remove lapse` |
| .rpm | `sudo dnf remove lapse` |
| Gentoo | `sudo emerge --deselect media-video/lapse && sudo emerge --depclean` |
| Nix | `nix profile remove lapse`, ya da NixOS yapılandırmandan kaldır |
| Flatpak | `flatpak uninstall io.github.canersin.Lapse` |
| AppImage | Dosyayı sil |
| `install.sh` | Aynı klasörden `./uninstall.sh` (sistem kurulumu için `sudo`; `--purge` ayarları da siler) |
| `make install` | `make uninstall` (onunla kurduysan `sudo` ile) |

`install.sh`'ten bir pakete geçiyor musun? Önce eski kopyayı kaldır. Yoksa menü
girdisi ve `lapse` komutu `~/.local` içindeki eski olanı çalıştırmaya devam eder.

Kliplerin ve ayarların korunur. Onları da silmek istersen `~/Videos/Lapse` ve
`~/.config/lapse` klasörlerini sil.

## Kaynak koddan derleme

Rust'a (stable, [rustup](https://rustup.rs) üzerinden veya dağıtımının paketleriyle), `pkg-config`'e ve ALSA geliştirme dosyalarına ihtiyacın var:

| Dağıtım | Komut |
|---|---|
| Arch | `sudo pacman -S --needed rust pkgconf alsa-lib` |
| Debian / Ubuntu | `sudo apt install cargo pkg-config libasound2-dev` |
| Fedora | `sudo dnf install cargo pkgconf alsa-lib-devel` |
| Gentoo | `sudo emerge --ask dev-lang/rust media-libs/alsa-lib` |
| Alpine | `sudo apk add cargo pkgconf alsa-lib-dev make libxkbcommon-x11` |
| Void | `sudo xbps-install cargo pkg-config alsa-lib-devel make libxkbcommon-x11` |

glibc ve musl üzerinde derleniyor. Sonra:

```bash
git clone https://github.com/canersin/Lapse.git
cd Lapse
cargo build --release
./target/release/Lapse start
```

`make` de aynı şekilde derliyor, `make install` ise kuruyor (bak
[Gentoo](#gentoo-make-ile-derlenir)). `cargo test` testleri çalıştırır.

Paket tarifleri:

| Dosya | Ne olduğu |
|---|---|
| `packaging/arch/lapse-bin/PKGBUILD`, `packaging/arch/lapse-git/PKGBUILD` | AUR tarifleri |
| `packaging/debian/control` | .deb meta verisi |
| `packaging/rpm/lapse.spec` | .rpm tarifi |
| `packaging/gentoo/ebuild.py` | `Cargo.lock`'taki crate'lerle ebuild'u yazıyor |
| `packaging/appimage/AppRun` | AppImage başlatma betiği |
| `io.github.canersin.Lapse.yml`, `flatpak/` | Flatpak manifest'i; `flatpak/cargo-sources.py` crate'leri listeliyor |
| `flake.nix`, `nix/package.nix` | Nix flake |

## Sorun bildirimi

Lapse her ekran kartında ve her dağıtımda test edilemiyor, o yüzden bildirimler
çok işe yarıyor, "çalışıyor" olanlar bile.

- **Pencereden**: Hakkında > **Sorun bildir**, veya Ayarlar > Gelişmiş > **Hata bildir**. Lapse `lapse-report.txt` dosyasını yazıyor, bulunduğu klasörü açıyor ve sürümün, sistem, masaüstü, ekran kartı ve kurulum yöntemin doldurulmuş bir GitHub issue'su açıyor. Ne olduğunu anlat ve dosyayı ekle. **Bilgisayarımda çalışıyor** kısa bir uyumluluk bildirimi açar.
- **Komut satırından**: `lapse report` aynı dosyayı yazıyor ve iki linki de yazdırıyor.

Rapor; ayarlarını, `daemon.log`, `recorder.log` ve `gui.log` dosyalarının son
150 satırını içeriyor. Ana klasörün `~` ile, kullanıcı adın `<user>` ile
değiştiriliyor, Discord webhook linkleri de kaldırılıyor. Emin olmak
istiyorsan eklemeden önce bir oku. Issue açmak için ücretsiz bir GitHub hesabın
olmalı.

## Lisans

Lapse, [GNU General Public License v3.0](LICENSE) altında ücretsiz bir yazılımdır.
Simgeleri Google'ın [Material Symbols](https://fonts.google.com/icons) setidir, [Apache License 2.0](assets/MATERIAL-SYMBOLS-LICENSE.txt) altındadır.

Kaynak kodu, sürümler ve hata bildirimleri: <https://github.com/canersin/Lapse>
