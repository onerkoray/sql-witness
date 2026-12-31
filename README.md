# SQL Witness · 0.18.0-dev.2

[**Kararlı 0.17.0 sürümünü indir**](https://github.com/onerkoray/sql-witness/releases/tag/v0.17.0) · [Sürüm notları](SURUM-0.17.0.md) · [Canlı panel örneği](https://sqlwitness.korayoner.dev/#monitor) · [Çevrimdışı panel](SQL-Witness-Watch.html)

[Cite v0.17.0](CITATION.cff) · [DOI 10.5281/zenodo.25832222](https://doi.org/10.5281/zenodo.25832222)

Bu dal [0.18.0 geliştirme önizlemesini](GOZLEMLENEBILIRLIK.md) içerir. İzleyici olağan dışı artışları kendi geçmişinden öğrenir. `pg-lineage` ile belirli bir andaki bağımlılıkları sorgulayabilir, panelde bir tablodan beslenen sonuçları seçebilir ve izleri OpenTelemetry alıcısına gönderebilirsin.

[Anomaliyi ve değişen sorgu yolunu incele](https://sqlwitness.korayoner.dev/#investigate) · [Grafana panosu](web/sql-witness-grafana.json) · [İki zamanı karşılaştır](GOZLEMLENEBILIRLIK.md#karşılaştırma)

PostgreSQL yazmalarının hangi sorguları ve sonuç hücrelerini etkilediğini izle. `pg-track --watch` tek veritabanını, `pg-monitor` 16 kaynağa kadar ayrı WAL bağlantılarını yönetir. `pg-history` ile kalıcı ölçümleri bir zaman aralığında karşılaştır. [Kurulum ve izleme kılavuzu](CANLI-IZLEME.md) alarm kurallarını, webhook teslimini ve Prometheus ayarlarını içerir.

[Artımlı izleme](IZLEME.md) ile değişen tablolara bağlı sorguları yeniden hesapla. PostgreSQL için [WAL](IZLEME.md#wal) veya tetikleyici günlüğü kullanabilirsin. [Sekiz yazıcılı deney](wal-validation.json) ve [milyonluk taramalar](web/impact-validation.json) yerel sentetik verilerle doğrulanır. [Son yayımlanmış sürüm](https://github.com/onerkoray/sql-witness/releases/latest).

[Etkileşimli grafiği aç](https://sqlwitness.korayoner.dev/#lineage-graph) ve aynı bakiyeyi oluşturan farklı kayıtları incele. 0.15.0 ile SQLite ve PostgreSQL üzerinde [paralel kaynak taraması](NEDENSELLIK.md) yapabilirsin. Çevrimdışı kullanım için [pencere örneğini](SQL-Witness-Graph.html#lin-map), [iki hücreli raporu](SQL-Witness-Graph-Joint.html#lin-map) veya [100.000 adaylı analizi](SQL-Witness-Parallel.html#lin-map) aç. [Yerel ölçümler](parallel-validation.json) tek ve dört işçinin sonuçlarını karşılaştırır.

0.14.0 ile [birden fazla hücreyi birlikte açıklayabilir](NEDENSELLIK.md), binlerce kayıt arasından aday seçebilir ve Shapley katkılarını güven aralıklarıyla inceleyebilirsin. [8.192 kayıtlı canlı örneği dene](https://sqlwitness.korayoner.dev/#causal-lab) veya [çevrimdışı raporu](SQL-Witness-Screen.html#lineage) aç. [Arama sonuçları](screen-validation.json) ve [örnekleme denetimi](shapley-validation.json) yerel sentetik verilere dayanır.

[Canlı demo](https://sqlwitness.korayoner.dev/) · [İndir](https://github.com/onerkoray/sql-witness/releases/latest) · [OSS dizini](https://oss.korayoner.dev/#sqlwitness) · [Hata bildir](https://github.com/onerkoray/sql-witness/issues) · [MIT](LICENSE)

Trace a result back to its source records in SQLite and PostgreSQL. Compare two queries, identify the smallest sets of selected records that explain a difference and measure their contributions. [Try the interactive example](https://sqlwitness.korayoner.dev/#cause-demo).

**İki SQLite veya PostgreSQL sorgusu aynı toplamı verirken farklı siparişleri mi sayıyor?** SQL Witness, toplama işleminden önceki satırları karşılaştırır. Bir rapor değişikliğini inceleyen geliştirici için tasarlanmış Rust tabanlı bir komut satırı aracıdır.

## Farkı hangi kayıtlar açıklıyor?

[SQLite örneği](SQL-Witness-Causes.html#lineage) · [PostgreSQL örneği](SQL-Witness-Causes-Postgres.html#lineage) · [Komutlar ve hesaplama yöntemi](NEDENSELLIK.md)

İlk sorgu satışları topluyor. Yeni sorgu 80 birimden başlayan satışlara 30 birim indirim uyguluyor. Sonuçlar 140 ve 110. Tek bir satışı çıkarmak farkı kapatmıyor. 11 ve 12 numaralı satışları birlikte çıkarınca iki sonuç da 40 oluyor. Aynı hedefe ulaşan üç çift daha var.

`--lineage --focus "[1]" --column total --trace-rows 4 --explain` seçili kayıtları küçük kümelerden başlayarak sınar. `--show-keys` ile tekil etkileri ve uygun durumlarda her kaydın farktaki payını görebilirsin. [Doğrulama](causal-validation.json) tüm sıraları bağımsız hesaplayarak payları kontrol eder.

## Veri kökeni

[Örnek grafiği aç](SQL-Witness-Audit.html#lineage) · [Kullanım kılavuzu](VERI-KOKENI.md) · [Doğrulama](lineage-validation.json)

`--lineage` ile SQLite ve PostgreSQL sonuç sütunlarının doğrudan kaynağını incele. Hesaplanan alanları SQL işlemleri ve ara sorgular boyunca izle. SQLite'ta hücreyi hangi kayıtların birlikte değiştirdiğini gör. Çıktı sabit kalırken kaynak değişikliklerini denetlemek için `--fail-on lineage` kullan.

[Aynı bakiyeyi veren iki pencere sorgusunu incele](SQL-Witness-Window.html#lineage). Her iki sorgu da 102 numaralı işlem için 1.000 döndürür. İade kaydı çıkarıldığında yalnızca ikinci sonuç değişir. Raporda `UNION ALL` dallarını, tutarları ve pencerenin sıralama koşullarını ayrı ayrı izleyebilirsin.

### Bir kayıt değişirse hangi hücreler etkilenir?

[SQLite](SQL-Witness-Effects.html#lineage) ve [PostgreSQL](SQL-Witness-Effects-Postgres.html#lineage) raporlarında **entries · [1] · amount → 125** deneyini seç. İlişkili alt sorgu birikimli toplamı, pencere sorgusu son iki kaydın toplamını hesaplar. Aynı kayıt değişikliğinde ilk sorguda altı, ikinci sorguda üç hücre etkilenir. Aşağıdaki örnek için Windows paketini çıkar ve yeni bir veritabanı kullan.

~~~powershell
python -c "import sqlite3,pathlib; db=sqlite3.connect('effects.sqlite'); db.executescript(pathlib.Path('examples/effects.sql').read_text()); db.close()"
.\sql-witness.exe audit --db effects.sqlite --key id --before examples/effects-before.sql --after examples/effects-after.sql --lineage --all-effects --source 'entries=[1]' --vary entries.amount=125 --show-keys --html impact.html
~~~

[INTERSECT ve EXCEPT örneğinde](SQL-Witness-Sets.html#lineage) 81 numaralı engeli seç. Aynı kayıt bir sorgudan çıkar ve diğerinde görünür. [Kapsam ve JSON alanları](VERI-KOKENI.md) · [Bağımsız doğrulama](effects-validation.json)

### Büyük tablolarda hücre etkisi

Gruplu bir pencereyi incelerken mümkünse `PARTITION BY` sütununu sonuç anahtarına ekle. Örneğin `--key zone,slot --focus "[144,250000]" --focus-only` ile motor, ilgili bölümün tüm üyelerini pencereyi hesaplamadan önce seçebilir. [Çalışma koşulları](VERI-KOKENI.md) ve [iki milyon satırdaki yerel ölçümler](PERFORMANS.md) indeksin ve eşzamanlı istemcilerin etkisini gösterir.

### Özyinelemeli CTE ile seviyelere göre toplam

[SQLite raporu](SQL-Witness-Tree.html#lineage) · [PostgreSQL raporu](SQL-Witness-Tree-Postgres.html#lineage) · [100.000 satırda yerel yük testi](PERFORMANS.md)

İki sorgu da 1. seviyede **300** döndürür. İlk sorgu 0 ve 1. seviyeleri, ikincisi 2 ve 1. seviyeleri toplar. 40 numaralı kaydı seç. İlk sonuç 300 kalırken ikinci sonuç 230’a düşer. Aynı SELECT içindeki `GROUP BY`, `HAVING` ve `SUM(SUM(amount)) OVER (...)` adımlarını [örnek sorguda](examples/tree-before.sql) inceleyebilirsin.

### CTE ve pencere hesaplarında kaynak adayları

10.005 kayıttan başlayan [SQLite](SQL-Witness-Window.html#lineage) ve [PostgreSQL](SQL-Witness-Stages-Postgres.html#lineage) örneklerinde **Aday kayıtlar** bölümünden 104 numaralı iadeyi seç. Motor seçilen hücreden geriye doğru ilerleyip her sorgunun penceresini, birleşim dallarını ve kaynak kimliklerini bulur. İki sorguda toplam dört ayrı aday için on tekli ve ikili deney yapar. [Pencere sınırlarının bağımsız doğrulaması](stages-validation.json) altı farklı çerçeveyi kapsar.

### 100.003 ödeme arasından tek hücreye git

[SQLite raporu](SQL-Witness-Focus.html#lineage) · [PostgreSQL raporu](SQL-Witness-Postgres.html#lineage) · [Test sonuçları](focus-validation.json)

`--focus` sonuç anahtarına uyan kaynak adaylarına, `--column` seçili değeri sağlayan tablolara öncelik verir. `--focus-only` ile yalnız o anahtarı karşılaştırabilirsin. PostgreSQL’de deneyi açmak için ayrıca `--trace-rows 3` gibi pozitif bir bütçe ver. [Örnek komutlar](VERI-KOKENI.md) her iki motorun sınırlarını açıklar.

## Birleşik inceleme

`audit` iki sorgunun çıktılarını anahtarla eşleştirir, hücre farklarını bulur, kaynak satırların etkisini ölçer ve küçük bir karşı örnek arar. [Kullanım ve sınırlar](AUDIT.md) · [Örnek inceleme](SQL-Witness-Audit.html)

~~~powershell
.\sql-witness.exe audit --demo --lineage --depth 3 --show-keys --html inceleme.html
~~~

## İlk deneme

Windows ZIP dosyasını çıkarıp PowerShell'i paketin klasöründe aç. SQLite uygulamaya gömülüdür.

~~~powershell
.\sql-witness.exe demo --show-keys
~~~

İki sorgu da 3 sipariş ve 1.250 birim gösteriyor. Etiket tablosu eklendiğinde 101 iki kez sayılıyor, 102 ise kayboluyor. Her iki tutar 500 olduğu için toplam değişmiyor. Testlerde 101'in tutarını 501 yapınca toplamlar 1.251 ve 1.252 oluyor. Demo bellekte çalışır.

## Karşı örneği yeniden çalıştır

[Örnek rapor](SQL-Witness-Demo.html) · [Olgunluk planı](FAZLAR.md) · [Doğrulama](validation.json) · [Yöntemler ve ölçümler](KARSILASTIRMA.md)

~~~powershell
.\sql-witness.exe demo --probe orders.id.amount --plan --show-keys --html deneme.html
~~~

Araç, 101 numaralı siparişin tutarını bellek kopyasında 500'den 501'e yükseltir. İki sorgunun başlangıç toplamı 1250 iken yeni toplamlar 1251 ve 1252 olur. İlk duruma döndüğünde bütün kayıtları yeniden karşılaştırır ve denemeyi ikinci kez çalıştırır. HTML raporunda grupları filtreleyebilir, kimlikleri arayabilir ve görünen sonuçları yazdırabilirsin. Var olan dosyanın üzerine yazılmaz.

### Aramanın anlamı

`--probe tablo.anahtar.değer` tek sütunlu birincil anahtarı ve değiştirilecek sütunu belirtir. Yazımı şemadakiyle aynı olmalı. En fazla 128 MiB boyutunda SQLite kaynakları, tetikleyicisiz hedef tablolar ve tamsayı değerler desteklenir. Birincil anahtarın kendisi değiştirilemez. Kaynak bağlantısı salt okunur açılır. Denemeler SQLite yedekleme API'siyle oluşturulan bellek kopyasındadır.

Öncelik katkısı değişen kimliklerdedir. Kalan adaylar anahtar sırasıyla alınır. `--probe-rows` varsayılan olarak 32, en çok 1000 adayı sınar. Varsayılan değişiklik ±1 birimdir. `--radius 12` ile seçilen adaylar önce +1 ve −1, sonra +2 ve −2 şeklinde sınanır. İlk doğrulanan örnekte durulur. En büyük mesafe 10.000 birimdir. `--trial-limit` atlananlar dahil en fazla 2.048 denemeye izin verir, üst sınır 100.000. Bir gruptaki mevcut özet farkı, başlangıçta özetleri eşleşen diğer grupların incelenmesini durdurmaz. Şema kısıtlarını veya tamsayı aralığını aşan değişiklikler atlanır. Çıktıdaki `evaluated` yeniden doğrulama dışındaki geçerli deneme sayısıdır. `--limit` yalnızca çıktı ayrıntılarını sınırlar.

| Durum | Anlamı |
|---|---|
| verified | İki çalışma aynı farklı sonucu üretti. |
| already_different | Başlangıçta görünen grupların tamamının özeti farklı, arama yapılmadı. |
| budget_exhausted | Adaylar veya mesafeler bitmeden deneme sınırına ulaşıldı. |
| no_valid_trial | Geçerli aday veya değişiklik yok. |
| not_found | Belirlenen sınırlar içinde sonuçları ayıran değişiklik görülmedi. |

Karşı örnek bulunamaması eşdeğerlik kanıtı sunmaz. CI'da doğrulanmış bir örnek bekliyorsan JSON'daki `probe.status` alanını ayrıca kontrol et. `--plan` SQLite'ın iki EXPLAIN QUERY PLAN çıktısını verir. Plan farkı tek başına bir hatayı göstermez.

### Doğrudan PostgreSQL bağlantısı

`postgres` komutu iki sorguyu tek bir salt okunur işlemde çalıştırır. Katkı ve çokluk karşılaştırması için üç sütun döndür. Hücre farkları için `--key region,id` gibi bir benzersiz sonuç anahtarı tanımla. [Bağlantı kılavuzu](POSTGRESQL.md) · [16–19 testleri](postgres-validation.json)

~~~powershell
.\sql-witness.exe postgres --host db.example.org --database reporting --user report_reader --before examples/pg-before.sql --after examples/pg-after.sql --json
~~~

Parolayı gerekiyorsa `SQL_WITNESS_PGPASSWORD` ile yalnızca istemci işlemine ver. TLS sertifikası doğrulanır. Özel kök için `--ca` kullanılabilir. PostgreSQL kayıt etkisi deneyleri, seçilen kayıtları sorgunun girdisinden dışlar. Sonlu karşı örnek araması SQLite ile sınırlıdır.

### PostgreSQL dosya aktarımı

`examples/postgres.sql` iki sorgunun satırlarını tek PostgreSQL ifadesinde üretir. Örnek sentetiktir. Kendi raporun için iki sorguyu ve kaynakları değiştir. Yetkili bir bağlantıda UTF-8 çıktı kullan. Yeni bir dosya adı seç.

~~~powershell
$env:PGCLIENTENCODING = 'UTF8'
psql -X -qAt -v ON_ERROR_STOP=1 -f examples/postgres.sql -o sonuclar.jsonl
if ($LASTEXITCODE -eq 0) { .\sql-witness.exe replay --input sonuclar.jsonl --show-keys }
~~~

Sunucu olmadan `replay --input examples/orders.jsonl` aynı örneği çalıştırır. Satırlar `["before",grup,kimlik,değer]` veya `["after",grup,kimlik,değer]` olmalı. Son kayıt `["end",önceki_adet,yeni_adet]` biçimindedir. Eksik veya yanlış sayılı aktarım reddedilir. Satır başına sınır 1 MiB. Sayı kontrolü verinin kökenini doğrulamaz. Dışa aktarılan dosya ham kimlikleri içerir, paylaşmadan önce koru. Replay yalnızca sonuçları okur. Canlı PostgreSQL bağlantısı, deneme ve plan analizi bu kipte yoktur.

## Kendi raporunu incele

Aynı veri dosyasına uygulanacak iki UTF-8 SQL dosyası hazırla. Her dosyada bir parametresiz, deterministik SELECT bulunmalı. Sorguların her biri toplama öncesindeki kayıtları aşağıdaki sırayla döndürmeli.

| Sütun | SQLite tipi | Anlamı |
|---|---|---|
| group_key | TEXT veya INTEGER | Örneğin rapor ayı. Tek grup için sabit 1 kullan. |
| row_id | TEXT veya INTEGER | Kaynak kaydın iki sorguda da aynı kalan kimliği |
| value | INTEGER | Kayıt başına katkı. Para için kuruş, sayım için 1 kullan. |

Örneğin önceki raporun temel sorgusu şöyle olabilir.

~~~sql
SELECT region AS group_key, id AS row_id, amount AS value
FROM orders;
~~~

Yeni rapor etiket tablosunu hesaba katıyor.

~~~sql
SELECT o.region AS group_key, o.id AS row_id, o.amount AS value
FROM orders AS o JOIN labels AS l ON l.order_id = o.id;
~~~

~~~powershell
.\sql-witness.exe check --db .\shop.sqlite --before .\examples\before.sql --after .\examples\after.sql --show-keys
~~~

Örnek dosyalar için gereken tablolar `examples/orders.sql` içinde. Demo bunları otomatik oluşturur. Kendi veritabanına uygulama. Kendi sorgularında alanları uygun şekilde eşleştir.

## Rapor ve otomasyon

- **unchanged** grubun bütün (kimlik, değer) çiftleri ve tekrar sayıları aynı.
- **contribution_changed** adet, toplam, en küçük ve en büyük değer aynı. Bu özetleri oluşturan kayıtlar veya tekrarlanma sayıları değişmiş.
- **summary_changed** en az bir özet alanı değişmiş, grup kaybolmuş veya yeni grup eklenmiş.

Özet değişikliği önceliklidir. Her iki değişiklik türünde de farklar gösterilir. İki sorgu da boşsa karşılaştırılan grup sayısı sıfır olur. Sıra önem taşımaz. Metin ve sayı kimlikleri birbirinden ayrıdır. NULL kabul edilmez. Toplamlar i128 ile hesaplanır ve JSON'da ondalık metin olarak iletilir.

~~~powershell
.\sql-witness.exe demo --json --fail-on any
$LASTEXITCODE
~~~

| Seçenek | Etkisi |
|---|---|
| `--fail-on never` | Varsayılan. Başarılı değerlendirme 0 döndürür. |
| `--fail-on summary` | Özet değişmişse 1 döndürür. |
| `--fail-on any` | Başlangıçta fark veya doğrulanmış karşı örnek varsa 1 döndürür. |
| `--limit 10` | Grup başına ilk 10 farkı gösterir. Tüm farklar hesaba katılır. |
| `--max-rows 1000000` | Sorgu başına satır sınırı aşılırsa değerlendirmeyi durdurur. |
| `--show-keys` | Grup ve satır kimliklerini gösterir. |
| `--strict` | İki boş sonuç ve doğrulanmış örnek yoksa, geçerli deneme yapılamazsa veya bütçe tükenirse 2 döndürür. |
| `--counts-only` | JSON olarak yalnız grup ve deneme sayılarını, durumu ve biçim bilgisini yazar. Plan, HTML ve kimlik seçenekleriyle kullanılamaz. |

İşlem hataları 2 döndürür. Katı denetim eksik incelemede önce raporu üretip sonra 2 döndürür. CI için hem çıkış kodunu hem de durumu incele. Gizlenen kimliklere rağmen değerler, özetler ve hata metinleri hassas olabilir.

### Büyük ve sıralı sonuçlar

İki sorgu da `ORDER BY group_key COLLATE BINARY, row_id COLLATE BINARY, value` sırasını sağlamalı. `--ordered` iki akışı birleştirir, yinelenen satırları sayar ve bir sıra ihlalinde kısmi sonuç yazmadan durur. Bellek kullanımı SQLite sıralamasına ve raporda tutulan grup ve kayıt ayrıntılarına bağlıdır. Yalnızca `check` ile kullanılır. `--probe` ayrı bir çalıştırma gerektirir.

~~~powershell
.\sql-witness.exe check --db shop.sqlite --before examples/ordered-before.sql --after examples/ordered-after.sql --ordered --strict --counts-only --fail-on any
~~~

Örnek siparişlerde beklenen çıkış kodu 1, katkısı değişen grup sayısı 1. `--counts-only` yürütme hatalarındaki ayrıntıları gizler. Komut satırı parametreleri ile kabuk günlüğünü ayrıca değerlendir. Sayılar da hassas olabilir.

## Sınırlar

İki sorgu tek salt okunur SQLite işlemi içinde yürür. Veritabanı dosyası oluşturulmaz. Araç yazma, ATTACH, PRAGMA ve bazı işlevleri reddeder. Yalnızca güvendiğin SQL ve dosyaları kullan. Zaman, ortam veya sıra bağımlı ifadeler farklı sonuç verebilir. Sorgular için yaklaşık 60 saniyelik SQLite yürütme kontrolü vardır. Standart kip farklı kayıtları bellekte tutar.

Değişim inceleme nedenidir. Doğru sorguyu iş kuralı belirler. Araç genel SQL eşdeğerliğini kanıtlamaz, toplulaştırılmış bir sonuçtan kaynak kimliklerini tam olarak türetemez ve veriyi değiştirmez.

## Civil Day Atlas ile tekrar

`--db` ile Civil Day Atlas 1.2.0 içindeki `release/weather/weather.sqlite` dosyasını seç. `examples/atlas-before.sql` ve `examples/atlas-after.sql` sorguları eksiksiz saatlik çiftleri seçip her pencere için ölçümleri yeniden okur.

~~~powershell
$r = .\sql-witness.exe check --db .\weather.sqlite --before .\examples\atlas-before.sql --after .\examples\atlas-after.sql --json --limit 0 | ConvertFrom-Json
$r | Select-Object unchanged,summary_changed,contribution_changed
~~~

Beklenen sonuç 0, 1.553 ve 404. Bu özel örneklemdeki farklar hatalı rapor oranını göstermez. Veritabanı pakete dahil değildir. Kaynaklar [Civil Day Atlas](https://github.com/onerkoray/civil-day-atlas), [Meteostat](https://meteostat.net/) ve [NOAA NCEI ISD Lite](https://www.ncei.noaa.gov/products/land-based-station/integrated-surface-database). Ölçümler [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) kapsamındadır.

## Kaynaktan derleme

Rust ve C derleyicisi bulunan sistemlerde `cargo test --locked` ve `cargo build --locked --release` kullan. Varsayılan yapı SQLite kaynak kodunu derler. Bu bilgisayarda Windows için alternatif olarak `build-windows.ps1` GNU Rust araçlarını, Rust ile gelen LLD bağlayıcısını ve Zig derleyicisini kullanır. Bu yol bağımlılıkların Cargo önbelleğinde olmasını gerektirir. Zig yerel olarak eksikse `python -m pip install --no-deps --only-binary=:all: --target target/tooling ziglang==0.13.0` komutuyla kurulabilir. Ardından yeni bir PowerShell oturumunda `./build-windows.ps1` çalıştır. Çıktı `target/windows/release/sql-witness.exe` konumundadır.

## Doğrulama ve proje sayfası

Yayımlanan sürümü kontrol etmek için [canlı yayın testini](https://github.com/onerkoray/sql-witness/actions/workflows/live.yml) çalıştır. Aynı testi Node.js 22 ve Chrome kurulu bir makinede `npm ci --ignore-scripts` ve `node scripts/live-test.mjs` ile başlatabilirsin. Bu test canlı siteyi ve OSS kaydını masaüstü ve mobil genişliklerinde açar. GitHub sürümünden üç arşivi indirir, [SHA-256 listesini](SHA256SUMS.txt) ve her dosyanın özetini denetler. İndirdiği uygulamayı çalıştırmaz.

Windows paketinde imza yoktur. İndirdiğin dosyanın özetini PowerShell’de `Get-FileHash .\SQL-Witness-0.17.0-Windows-x64.zip -Algorithm SHA256` ile hesaplayabilirsin.

Kaynak paketinde `python -B benchmark.py target/windows/release/sql-witness.exe` ölçümleri üretir. `python -B verify.py target/windows/release/sql-witness.exe --stress` bağımsız kontrolleri çalıştırır. Python 3.10+ gerekir. `--atlas` yerel weather.sqlite dosyasını, `--pg-bin` PostgreSQL kurulumunun bin klasörünü alır. İkincisi geçici bir dizinde yeni bir küme oluşturur, sunucuyu tek kullanıcı kipinde ağ dinleyicisi olmadan çalıştırır, ardından geçici dosyaları temizler. Var olan PostgreSQL kümesine bağlanmaz.

`web/index.html` ana sayfası İngilizce açılır. TR düğmesiyle Türkçeye geçilir. Demo cihazda sql.js çalıştırır. HTML raporu Rust aracının çıktısıdır. Ortak site kiti ve yazı tipleri için lisans dosyaları `web` içinde yer alır. SQL Witness kaynak kodu [MIT](LICENSE) lisanslıdır. Site kiti, logolar, üçüncü taraf bağımlılıklar, yazı tipleri ve dış veri kaynakları kendi koşullarına tabidir.

Sürekli izleme ve web paneli denemelerini yeniden üretmek için [yerel doğrulama adımlarını](CANLI-IZLEME.md#yerel-doğrulama) izle.

Paketleme aşamasında `scripts/package.py`, Windows uygulamasının SHA-256 özetini 15 dakikalık deneyin `soak-validation.json` raporundaki `executable_sha256` alanıyla karşılaştırır. Yeniden derlediğinde deneyi tekrarla.

Yeni bir sürümde ara sorgu örneğini kaynak paketinden üretmek için `python -B scripts/build-lineage.py target/windows/release/sql-witness.exe` çalıştır.

Sayfayı yeniden oluşturmak için `npm ci --ignore-scripts` ve `npm run build` çalıştır. İsteğe bağlı olarak `node scripts/build-site.mjs PROFIL_KLASORU` yerel onerkoray profil deposundan OSS dizinini ayrı bir klasöre üretir. Profil deposuna yazmaz. `scripts/project.json` ve profil deposundaki katalog kaydı aynı olmalıdır. Vercel, `node scripts/publish-site.mjs` ile statik dosyaları hazırlar ve indirmeleri sürüme sabitlenmiş GitHub bağlantılarına yönlendirir. Siteyi tam indirmelerle test etmek için önce Windows ve kaynak ZIP dosyalarını kök dizinde hazırla, ardından `npm run build` ve Chrome kurulu bir bilgisayarda `npm test` çalıştır. Site paketinde `web` klasörü tek başına statik barındırmaya hazırdır. `oss-preview` yalnızca yerel katalog denemesi içindir.
