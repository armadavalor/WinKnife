# Kızıl Yelken

WinKnife için özgün göl manzarası. Bulutlar dağların üzerinden geçer, tekne hafifçe salınır, yansımalar dalgalarla kırılır. Gece yıldızlar belirir.

## Çalıştırma

WebGL2 destekleyen bir pencerede `index.html` dosyasını açın. Dağıtım için yalnızca `index.html`, `main.js` ve `wallpaper.json` gerekir. Kabul görselleri çalışırken yüklenmez. Dış bağımlılık ve ağ isteği yoktur.

- `?t=18:30` palet saatini sabitler. Su ve bulutlar hareket etmeyi sürdürür.
- `?hiz=60` yerel saatten başlayarak her saniyede bir dakika ilerler. `?t=05:00&hiz=600` belirtilen saatten başlar.
- `?fps=15` kare hızını düşürür. Üst sınır 30 fps'dir.
- `?monitors=[{"x":0,"y":0,"w":1920,"h":1080},{"x":1920,"y":120,"w":1280,"h":960}]` iki bağımsız kadraj çizer. JSON URL kodlamasıyla da verilebilir. Ölçüler fiziksel pikseldir. Sol üstten ölçülen y değeri GL için alt kenara dönüştürülür. Parametre yoksa tek kadraj tüm pencereyi kaplar.
- `window.dispatchEvent(new Event('winknife:pause'))` döngüyü durdurur. `winknife:resume` yeniden başlatır. Gizli pencere ve kayıp GL bağlamı da çizimi durdurur. Bağlam geri geldiğinde shader programı yeniden kurulur.

## Renk ve saat

Sanzo Wada, *A Dictionary of Color Combinations*. [Dijital renk dizininden](https://sanzo-wada.dmbk.io/) seçilen sRGB örnekleri aşağıdadır. Sahne renkleri bu örneklerin karışımlarıdır.

| Kombinasyon | Kullanılan renkler |
| --- | --- |
| [60](https://sanzo-wada.dmbk.io/combination/60) | Pale Lemon Yellow `#FFF59E`, Dark Tyrian Blue `#0D2B52` |
| [67](https://sanzo-wada.dmbk.io/combination/67) | Olympic Blue `#4F8FE6`, Dark Tyrian Blue |
| [119](https://sanzo-wada.dmbk.io/combination/119) | Light Glaucous Blue `#A6E6DB`, Dark Tyrian Blue |
| [141](https://sanzo-wada.dmbk.io/combination/141) | Orange `#FF5200` |
| [245](https://sanzo-wada.dmbk.io/combination/245) | Carmine Red `#A10B2B`, Slate Color `#1B3644` |

Yerel saat anahtarları 00.00 ve 05.00 gece, 06.30 şafak, 08.00 ve 17.30 gündüz, 18.45 altın saat, 20.00 alacakaranlık, 21.30 ve 24.00 gecedir. Geçişler smoothstep eğrisiyle yumuşar. Renk örnekleri doğrusal RGB'ye açılır, paletler bu uzayda karıştırılır ve shader'a gönderilmeden önce sRGB'ye çevrilir. Yüzey tonları ve sabit gren ekran renklerine uygulanır. Gren yalnızca tam sayı ekran pikseline bağlıdır.

## Kabul ve ölçüm

[12.00](kabul/1200.webp) · [18.30](kabul/1830.webp) · [21.00](kabul/2100.webp) · [03.00](kabul/0300.webp)

Dört kayıpsız WebP, 1280 × 720 çözünürlükte, hareketin ilk anında üretildi. JavaScript'in verdiği renkler ve aynı GLSL kaynakları OpenGL ES 3.0 SwiftShader 4.1.0.7 ile çizildi. WebP dosyaları tekrar açılıp RGB verilerinin birebir korunduğu doğrulandı. 03.00 karesindeki 921.600 pikselin en koyusu **RGB(44, 59, 94) / #2C3B5E**. Bu değerde 597 piksel var. Doğrusal sRGB kanallarının 0,2126 / 0,7152 / 0,0722 ağırlıklı toplamı 0,04472. Gece alt sınırı grenden sonra uygulanır.

Başsız Chrome bu ortamda başlatılamadı. Tarayıcıda tekrar üretmek için 1280 × 720 fiziksel pikselde her saati `index.html?t=03:00` biçiminde açıp ilk çizimi yakalayın. Daha geç çekilen karelerde hareketli öğelerin konumu değişir. Monitör dönüşümü, DPI, kare sınırı, duraklatma, görünürlük ve bağlam yenileme davranışları Node.js altında taklit edilen tarayıcı olaylarıyla sınandı. Gerçek WinKnife çalıştırması doğrulanmadı.

## GPU yükü

Tek bağlam, monitör başına bir tam ekran üçgeni, dokusuz tek geçiş. MSAA, derinlik ve kalıcı çizim tamponu kapalıdır. 30 fps'de 1080p için yaklaşık 62,2 milyon, 4K için 248,8 milyon piksel/sn işlenir. Yük toplam monitör alanıyla artar. Su, manzarayı kaydırılmış koordinatlarda değerlendirir. Bunlar piksel sayısı tahminleridir. Donanımda süre veya güç ölçülmedi.
