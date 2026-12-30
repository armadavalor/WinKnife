<div align="center">

<img width="260" height="260" alt="WinKnife logosu" src="https://github.com/user-attachments/assets/02b97ebe-a96e-4508-9b20-208a2db247a1" />

# WinKnife

### Windows'un İsveç çakısı: tek uygulamada 26 araç, devamı da geliyor.

Ekranlar arasında geçin, parlaklığı ayarlayın, masaüstüne not bırakın, diskinizin haritasını çıkarın, yinelenen dosyaları bulun, başlangıç öğelerini düzenleyin, dosyaların kilidini açın, DNS değiştirin, Windows'u özelleştirin.<br>
Temizlik de var: her bulgunun bir nedeni vardır, temizlenen dosyalar önce karantinaya alınır.

[![CI](https://github.com/armadavalor/WinKnife/actions/workflows/ci.yml/badge.svg)](https://github.com/armadavalor/WinKnife/actions/workflows/ci.yml)
[![Son sürüm](https://img.shields.io/github/v/release/armadavalor/WinKnife)](https://github.com/armadavalor/WinKnife/releases/latest)
[![Lisans: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

[**İndir**](https://github.com/armadavalor/WinKnife/releases/latest) · [English](README.md)

[![20 saniyede WinKnife: gerekçeli tarama, karantina, geri yükleme, disk haritası, masaüstü ayarları, yapışkan notlar](assets/demo/demo.gif)](assets/demo/demo.mp4)

</div>

**Durum:** Yirmi altı araç uygulanmış durumda; güncel sürüm v0.7.1. Arayüz İngilizce ve Türkçe.

| Araç | İşlev |
| --- | --- |
| Ekranlar | Windows + P seçenekleri, her ekran için aç/kapa ve kayıtlı düzenler; tepsi menüsünde de var. Tanımadığı düzen, onaylamazsan 15 saniyede geri alınır. |
| Ekran parlaklığı | Ekranları tek tek ya da birlikte ayarlar; profiller ve destekleyen ekranlarda kontrast. |
| Yapışkan notlar | Masaüstünde biçimli notlar, listeler, hesaplar ve hatırlatıcılar; yalnız bu bilgisayarda saklanır. |
| Canlı duvar kağıdı | Hazır sahne, kendi videoların ya da HTML klasörlerin, Wallpaper Engine video ve web projeleri. Çevrimdışı çalışır, üstü kapanınca duraklar. |
| Görev çubuğu stili | Saydam, düz renk, bulanık ya da akrilik görev çubuğu; kapatınca ya da uygulamadan çıkınca Windows görünümü döner. |
| Disk temizleyici | Önce tarar; nedenleri ve riskleri gösterir. Seçilen dosyaları karantinaya taşır, önceki taramanın özetini gösterir. |
| Aynı dosyaları bulma | İçeriği aynı dosyaları, aynı içerikli klasörleri ve benzer görselleri bulur; seçilen kopyalar onayla karantinaya alınır. |
| Disk haritası | Klasörlerin kullandığı alanı gösterir; alt klasörleri incelemeyi sağlar. |
| Başlangıç uygulamaları | Desteklenen başlangıç girdilerini inceleme, devre dışı bırakma ve geri açma. Etki puanı bir tahmindir. |
| Kapatma zamanlayıcısı | Kapatma, yeniden başlatma veya uyku; geri sayım, uyarılar ve iptal. |
| Boş klasörler | Hiçbir derinlikte dosya içermeyen klasörleri bulur; seçilenler karantinaya taşınır. |
| Dosya kilidi açıcı | Bir dosyayı hangi programın açık tuttuğunu gösterir; kapanmasını isteyebilir. |
| Uyanık tut | Bilgisayarı (isteğe bağlı ekranı da) 24 saate kadar uyanık tutar. Hiçbir şey kaydedilmez. |
| Geri yükleme noktası | Sistem Koruması durumunu gösterir, geri yükleme noktası oluşturur (UAC istemi). |
| Eski paneller | 22 klasik Windows aracını tek sayfadan açar; bulunmayanlar devre dışıdır. |
| Ayarlar (Tweaks) | Geçerli kullanıcı için 27 geri alınabilir Windows ayarı; eski değer saklanır, Geri al onu koyar. |
| Bağlam menüsü | Sağ tık menüsü girdilerini sahibi ve yayıncısıyla listeler; bir girdiyi geçerli kullanıcı için geri alınabilir şekilde kapatır. |
| Hosts dosyası | Hosts dosyasını görüntüler ve düzenler; her kayıttan önce yedek ve fark gösterir (UAC istemi). |
| Kurulu uygulamalar | Win32 ve Store uygulamalarını yayıncı ve imzacıyla listeler (salt okunur); Windows'un Uygulamalar ayarını açar. |
| Kaldırma kalıntıları | Hiçbir kurulu programın sahiplenmediği uygulama verisi klasörleri; seçilenler karantinaya taşınır. |
| Büyük dosya arşivleyici | Uzun süredir dokunulmamış büyük dosyaları seçtiğin klasöre ya da sürücüye taşır. |
| Zamanlı tarama | Uygulama açıkken salt okunur temizleyici taramasını zamanında çalıştırır; otomatik karantina varsayılan olarak kapalı. |
| Ortam değişkenleri | Kullanıcı ve sistem değişkenlerini listeler; kullanıcı değişkenlerini fark önizlemesi ve Geri al ile düzenler. |
| Ağ | Hangi işlemin hangi portu dinlediği ya da kullandığı; DNS önbelleğini temizleme. Gerisi salt okunur. |
| Onarım kiti | Windows'un kendi SFC ve DISM denetimleri, her biri tek tıkla; tam komut önce gösterilir. Ağ yığını ve Windows Update sıfırlama da var. |
| DNS değiştirici | Ağ bağdaştırıcısı başına DNS sağlayıcısı seçer; önceki ayar saklanır ve geri konabilir. |

## Güvenlik ve gizlilik

Tarama salt okunurdur; temizlik öncesinde bulguları ve açıklamaları incelersin.
Normal dosya temizliği karantinadan geçer. Geri yükleme yalnızca dosya karantinada
kaldığı sürece mümkündür: süre ve boyut sınırları, uygulama açılışı dahil,
kalıcı temizliğe yol açabilir.

**Windows Geri Dönüşüm Kutusu'nu boşaltmak kalıcıdır** ve ayrıca onay ister.
Karantinadan geri alınamaz. Korunan sistem konumları için temizleme önerilmez.

Mevcut uygulama yerel kurallarla çalışır. İsteğe bağlı LLM desteği planlanmıştır,
henüz uygulanmamıştır. WinKnife bir kayıt defteri temizleyicisi, sürücü güncelleyici,
antivirüs ya da FPS artışı vaadi değildir.

**Ağ:** WinKnife başka sistemlere bilgi göndermez. Tek istisna isteğe bağlı güncelleme hatırlatıcısıdır; sen açana kadar kapalıdır. Açıksa günde en fazla bir kez GitHub Releases API'sinden `armadavalor/WinKnife` için son sürümü sorar ve bu isteğin dışında hiçbir şey göndermez. "Şimdi güncelle"ye tıklayıp onaylamadıkça hiçbir şey indirilmez veya kurulmaz; indirilen dosya çalıştırılmadan önce WinKnife'ın güncelleme imzasıyla (Authenticode değil) doğrulanır.

## Geliştirme ve katkı

Windows, Rust stable/MSVC, Visual Studio C++ Build Tools, Node.js 24 ve WebView2
gerekir. Depo kökünde:

~~~powershell
npm ci
npm run tauri dev
npm run check
npm run test:ui
cargo test --manifest-path src-tauri/Cargo.toml
npm run tauri build -- --bundles nsis
~~~

Sembolik bağlantı güvenlik testleri Windows Geliştirici Modu veya yükseltilmiş
bir test oturumu ister. Ayrıntılar [yayın yönergesinde](docs/RELEASING.md).

`--dry-run` yalnızca gerçek kapatma/uyku işlemlerini engeller; dosya temizliği,
başlangıç değişiklikleri ve karantina temizliğini engellemez.

Taşınabilir ZIP, uygulama ile gerekli `rules/` ve `wallpapers/` klasörlerini birlikte içerir.
Veriler Windows'un roaming uygulama verisindeki `com.winknife.app` klasöründe
kalır; ZIP kullanmak verileri USB belleğe taşımaz.

Küçük hata düzeltmeleri, testler, belgeler ve dikkatle incelenmiş kural paketi
katkıları değerlidir. [Katkı kurallarını](docs/CONVENTIONS.md),
[kural paketi biçimini](docs/RULES-FORMAT.md) ve ilgili
[modül belgesini](docs/modules/) okuyarak başla.

Derleme ayrıntıları [İngilizce README'de](README.md),
yayın kabul adımları [release belgesinde](docs/RELEASING.md).

MIT — [LICENSE](LICENSE).
