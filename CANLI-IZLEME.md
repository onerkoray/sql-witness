# SQL Witness 0.17.0 · Canlı veri kökeni

`pg-track --watch` PostgreSQL 16–19 üzerinde iki TLS bağlantısını açık tutar. Bir bağlantı `pgoutput` değişikliklerini, diğeri salt okunur bir anlık görüntü içinde bağımlı sorguları okur. Her tur bitince varsayılan olarak bir saniye bekler. Uçtan uca gecikme WAL'ın diske yazılmasına, ölçüm süresine, bekleme aralığına ve panelin yenileme süresine bağlıdır.

[Çevrimdışı panel örneği](SQL-Witness-Watch.html) PostgreSQL 19 denemesindeki gerçek ölçümleri içerir. HTML dosyasını indirip tarayıcıda aç. Seçiciden `sales`, `catalog` veya ayrı yük deneyi olan `load_test` kaydını aç. Bir bildirime tıklayarak o andaki sorguların durumunu karşılaştır.

## İlk çalıştırma

1. [Windows paketini](https://github.com/onerkoray/sql-witness/releases/tag/v0.17.0) aç veya `cargo build --locked --release` ile kaynaktan derle. Windows GNU derlemesinde yürütülebilir dosya `target/windows/release/sql-witness.exe` altındadır.
2. [WAL kurulumunu](IZLEME.md#wal) boş bir deneme veritabanında uygula. [Örnek kurulum](examples/pg-wal.sql) iki küçük tablo, yayın ve özel bir yuva oluşturur. Her izleyici için ayrı yuva ve kalıcı bir durum dosyası gerekir. Sorgu ve çoğaltma rollerinin parolalarını sırasıyla `SQL_WITNESS_PGPASSWORD` ve `SQL_WITNESS_WAL_PASSWORD` üzerinden ver.
3. Aşağıdaki komutu çalıştır. Yerel sunucu özel bir sertifika otoritesi kullanıyorsa `--ca kurum.pem` ekle.

```sh
target/release/sql-witness pg-track --host localhost --database demo --user witness_reader --wal-user witness_wal --publication sw_test_pub --wal-slot sw_test --manifest examples/pg-wal.json --state demo-wal.swtrack --ack-wal --watch --interval-ms 1000 --min-cells 1 --alerts bildirimler --dashboard 0
```

Terminalin hata akışına yazılan `http://127.0.0.1:…` adresini aç. Bu adres rastgele bir erişim yolu içerir. Paylaşma ve dış ağlara yönlendirme. Paneli kapatmak veya duraklatmak izleyiciyi durdurmaz. İzleyiciyi sonlandırmak için Ctrl+C kullan. Sonraki çalıştırmada aynı durum dosyası ve bildirim diziniyle devam et. Sorgu tanımları başlangıçta yüklenir. Değiştirdiğinde süreci yeniden başlat.

0.18.0 geliştirme sürümünde [anomali tespiti, arşiv haritası ve OpenTelemetry](GOZLEMLENEBILIRLIK.md) için ek seçenekler vardır. Kararlı 0.17.0 paketiyle bu seçenekleri kullanma.

## Etkiyi gözle

İlk ölçümden sonra ayrı bir yazıcı oturumunda bu üç işlemi sırayla çalıştır. Her seferinde paneldeki ölçüm saatinin yenilenmesini bekle.

```sql
UPDATE public.wal_sales SET amount = amount + 1 WHERE id <= 4;
UPDATE public.wal_sales SET amount = amount WHERE id = 1;
BEGIN;
UPDATE public.wal_tags SET label = 'beta' WHERE id = 1;
ROLLBACK;
```

İlk işlem dört bölge toplamı ve bir genel toplamı değiştirir. `totals` ve `overview` çalışır, `tags` önceki sonucunu kullanır. İkinci işlem WAL olayı üretir ama veri hücreleri aynı kalır. Üçüncü işlem geri alındığından görünmez.

Panel oturum toplamlarını, son 60 ölçümü ve son 25 bildirimi gösterir. Bildirimlerden birini seçerek o andaki sorgu sonuçlarını incele. **Son harekete dön** düğmesi ile yeniden güncel veriye geç. Sorgu adına tıklayarak girdileri, kaynak tabloları, değişen satır ve sütunları incele. WAL mesafesi, ölçüm başındaki onay konumuyla diske yazılmış WAL sınırı arasındaki bayt farkıdır. Başka tabloların WAL kayıtlarını da içerebilir. İşlenmeyi bekleyen satır sayısını veya disk tüketimini doğrudan göstermez.

## Seçenekler

| Seçenek | Davranış |
| --- | --- |
| `--watch --ack-wal` | Sürekli tüketim için her ikisi de gerekir. Tek seferlik komut ve tetikleyici günlüğü çalışmaya devam eder. |
| `--interval-ms` | Başarılı kontroller arasında 100–60.000 ms bekler. Varsayılan 1.000 ms. |
| `--max-polls` | Belirtilen sayıda başarılı ölçümden sonra çıkar. Atlanırsa süresiz çalışır. |
| `--min-cells` | Turdaki net değişen hücre sayısına göre bildirim eşiği belirler. Varsayılan 1. |
| `--alerts` | Yerel dizine her etki için ayrı bir JSON dosyası bırakır. Geçici dosyadan sabit bağlantı oluşturmayı destekleyen dosya sistemi gerekir. |
| `--dashboard` | Yalnızca yerel paneli açar. Portu otomatik seçmek için 0 ver. Seçenek verilmezse sunucu açılmaz. |
| `--retries` | Geçici bağlantı hatalarında 250 ms ile başlayıp 30 saniyeye kadar artan gecikmeyle yeniden dener. Varsayılan 5, üst sınır 30. |
| `--counts-only` | Sorgu ve tablo adlarını, satır örneklerini ve sütun ayrıntılarını raporlardan kaldırır. Durum dosyası yine özel tutulmalıdır. |

## Bildirim ve kurtarma

Standart çıktı her satırda bağımsız bir JSON nesnesi taşır. `kind` değeri ilk tam ölçümde `baseline`, sakin bir turda `idle`, eşik altı harekette `change`, etki bildiriminde `impact`, geçici bağlantı sorununda `retry` olur. `poll` oturumdaki başarılı ölçümleri, `generation` yerel durumun sürümünü sayar. Boş turlar normalde dosyayı yeniden yazmaz. İlk ölçüm alarm üretmez.

Bildirimleri tüketmek için `alert=true` olan satırları seç veya `--alerts` dizinindeki `impact-*.json` dosyalarını izle. Tarayıcı bildirimleri panelde kullanıcı izniyle açılır ve yalnızca sayfa açıkken çalışır. Tek kaynakta geçmişi korumak için `--history` kullan. Yerel dosya bildirimleri ayrıca etkinleştirilebilir. Dosyalar otomatik silinmez. Oturum kesintilerinde terminal ve tarayıcı bildirimleri kaçabilir.

İzleyici önce sonuçlarla bekleyen bildirimi aynı yerel duruma kaydeder. Bildirim dosyası oluşturulup doğrulandıktan sonra bekleyen kayıt temizlenir ve yuva ilerletilir. Yerel dosya yazılamazsa ilgili izleyici durur. Tek kaynaklı komut hata kodu 2 döndürür. Dizini düzeltip aynı komutla tekrar çalıştır. Aynı içerik için aynı dosya adı kullanılır. Bekleyen bildirim varken tek seferlik komutla devam edilemez. Her kaynak için ayrı bir durum dosyası ve özel bir yuva kullan.

## Sınırlar

- Ölçümler net farkı verir. İki ölçüm arasında değişip eski haline dönen değerler ayrı etki bildirimleri üretmez. Değişen tabloya bağlı sorgular tam olarak yeniden hesaplanır. WAL satırı ile sonuç hücresi arasındaki nedensellik ayrıca sınanmalıdır.
- Sürekli izleyici her turda [diske yazılmış WAL sınırına](https://www.postgresql.org/docs/16/functions-admin.html) kadar ilerler. Eşzamansız tamamlanan işlemlerin WAL olayları sonraki tura kalabilir. Yeniden çalıştırılan sorgular o anki görünür sonuçları okur.
- PostgreSQL’in [mantıksal çözümleyicisi](https://github.com/postgres/postgres/blob/REL_17_STABLE/src/backend/replication/logical/logicalfuncs.c) WAL kayıtlarını sırayla okur. Sessiz bir sunucuda diske yazılan son sayfa bir kaydın ortasında bitebilir. Önceki ölçüm onaylıysa ve bekleyen işlem boşluğu yoksa izleyici bu durumda önce bir işlem okumayı dener. Normal zaman sınırı 1,5 saniyeden uzunsa bu deneme 1,5 saniyeyle sınırlıdır. Hiç veri alınmadan süre dolarsa `wal_deferred=true` raporlanır. Panelde **WAL bekleniyor** görünür. Yuva ilerlemez, bir sonraki tur aynı konumu yeniden okur. Bu turda sıfır olay bildirilmesi bekleyen değişiklik olmadığını kanıtlamaz. Devam eden beklemelerde disk ve sunucu yükünü kontrol et.
- Uzun duraklamalar ve yayında işlem olmaması WAL birikimine neden olabilir. `restart_lsn`, `confirmed_flush_lsn`, `wal_status` ve boş diski izle. Deneme sonunda yuvayı [kurulum kılavuzundaki](IZLEME.md#wal) talimata göre kaldır. Bu komut sunucuda otomatik yuva oluşturmaz veya silmez.
- `--show-keys`, `--html` ve hata eşiğiyle çalışan `--fail-on` seçenekleri sürekli modda kullanılamaz. Panel sorgu, tablo ve sütun adları içerebilir. Yalnızca güvenilir cihazda kullan.

## Kalıcı ölçümler

Tek kaynaklı `pg-track --watch` komutuna `--history demo.sqlite --keep 10000` ekle. Her başarılı kontrol, sakin turlar dahil, bir ölçüm oluşturur. Varsayılan sınır kaynak başına 10.000 ölçüm, izin verilen aralık 1–10.000.000. Süre olarak karşılığı kontrol sıklığına göre değişir. Eski ölçümler silindiğinde SQLite boş alanı yeniden kullanabilir. Bu işlem dosyayı otomatik küçültmez.

Yeniden başlatmada son 60 ölçüm, saklanan son hareket ve en fazla 25 bildirim yüklenir. Oturum sayaçları sıfırdan başlar. SQLite dosyasını, yan dosyalarını ve durum dosyasını birlikte koru. Şifrelenmemiş geçmiş sorgu adları ve sütun bilgileri içerebilir. Gizlilik modunu, kaynak veya durum yolunu değiştirirsen ayrı bir geçmiş dosyası kullan. Aynı izleyiciyi yeniden başlatırken aynı yolları ver.

Daha eski ölçümleri salt okunur incelemek için örnek bir sorgu aşağıda.

```sql
SELECT datetime(time_ms / 1000.0, 'unixepoch') AS utc, kind,
       json_extract(report, '$.events') AS events,
       json_extract(report, '$.changed_cells') AS changed_cells
FROM measurements ORDER BY seq DESC LIMIT 200;
```

## Geçmişi zaman aralığıyla incele

Yerel panelde **Ölçüm geçmişi → Aralık seç** ile başlangıç ve bitişi tarayıcının saat diliminde gir. **Son saat** ve **Son 24 saat** seçenekleri sorguyu o an için yeniler. Sonuçlar canlı sayaçlardan bağımsızdır. Veritabanını değiştirince eski sonuç temizlenir.

Aynı geçmişi komut satırında salt okunur sorgulamak için Unix zamanını milisaniye olarak ver. Aşağıdaki örnek bir saatlik ölçümleri birer dakikalık dilimlerde özetler.

```sh
sql-witness pg-history --history demo.sqlite --from-ms 1767225600000 --to-ms 1767229200000 --bucket-ms 60000
```

Başlangıç dahil, bitiş hariçtir. Dilimler başlangıca göre hizalanır. Genişlik verilmezse en çok 60 dilim üretilir. Elle belirlenen genişlik için üst sınır 240 dilimdir. Ölçümsüz dilimler atlanır. Veri yoksa `totals.samples` sıfır, `first_ms`, `last_ms` ve ortalama süre boş olur. Saklama sınırı yüzünden aralığın bir kısmı kaybolmuş olabilir. Kaydın kapsadığı ilk ve son zamanı kontrol et.

Olay ve işlem sayıları tamamlanan yazmalara aittir. Hücre sayısı her turdaki net farkların toplamıdır. Aynı hücre birden fazla turda sayılabilir. Geçmişteki `poll_ms` değişikliklerin okunmasını ve sorgu hesaplamasını ölçer. Canlı süre yerel kayıt ile WAL onayını da içerir. Testler, zaman aralığının ölçüm zamanına göre seçildiğini doğrular. Bu zaman, işlemin veritabanında tamamlandığı anla aynı olmayabilir.

## Alarm kuralları

Tek kaynakta `--history demo.sqlite --rules examples/pg-alarms.json` kullan. Çoklu izlemede kaynağa `"rules": "pg-alarms.json"` ekle. Yol yapılandırma dosyasına göredir. [Örnek kurallar](examples/pg-alarms.json) bildirim için varsayılan hücre eşiğinin yerini alır. Kural seçtiğinde `--min-cells` verme.

| Alan | Davranış |
| --- | --- |
| `name` | 1–48 karakterli benzersiz ad. ASCII harf ve rakam, alt çizgi veya tire kullanılabilir. |
| `metric` | `events`, `changed_cells`, `wal_distance_bytes` veya `poll_ms`. |
| `min` | Pozitif alt sınır. Eşit değer de koşulu sağlar. |
| `consecutive` | Koşulu sağlayan ardışık başarılı ölçüm sayısı. Varsayılan 1. |
| `window` ve `factor` | Önceki 2–120 ölçümün ortalamasına göre sıçrama. İkisini birlikte ver. Çarpan 1’den büyük olmalı. |
| `cooldown_ms` | Aynı kuralın iki bildirimi arasındaki en az süre. Varsayılan 0. |

Örneğin son 20 ölçümün ortalaması 40 olay ise üç kat sıçrama ve 100 olay alt sınırı birlikte en az 120 olay gerektirir. İlk tam ölçüm alarm üretmez ve ortalamaya dahil edilmez. Pencere dolmadan sıçrama kuralı çalışmaz. Sakin ölçümler hesaba katılır. Hatalı bağlantı denemeleri ölçüm sayılmaz. Bir turda birden çok kural çalışırsa tek bildirim üretilir. `active_rules` eşleşen tüm kuralları, `alarms` ise o turda bildirilenleri listeler. Bir performans alarmında değişen hücre sayısı sıfır olabilir.

Kaynak başına en çok 32 kural tanımlanabilir. Pencere, ardışık ölçüm ve bekleme durumu SQLite işleminde korunur. Aynı dosyayla yeniden başlatma beklemeyi sıfırlamaz. Kuralların dosya içeriği değişirse yeni durumla başlanır. Kural adları bildirimlere yazılır. Bu adlarda kişisel veri veya gizli bilgi kullanma.

## Prometheus

0.18.0 önizlemesinde bu uçtan veri toplayan Prometheus kaynağını [Grafana panosuna bağla](GOZLEMLENEBILIRLIK.md#grafana).

`--dashboard 0` ile açılan canlı panelde **Prometheus metrikleri** bağlantısı bulunur. Panelin yerel adresinin sonuna `metrics` eklenir. Düzenli toplama için sabit bir port seç. Aşağıdaki örnekte aynı makinedeki Prometheus için portu ve rastgele yolu kendi oturumuna göre değiştir.

```yaml
scrape_configs:
  - job_name: sql-witness
    scrape_interval: 15s
    metrics_path: /OTURUM_YOLU/metrics
    static_configs:
      - targets: ["127.0.0.1:9147"]
```

Yol her açılışta değişir. Yapılandırmayı özel tut ve yeniden başlatmada güncelle. Uç nokta yalnızca yerel bağlantı kabul eder. Tek etiket `source` değeridir. Tek veritabanında `default`, çoklu izlemede kaynak takma adı kullanılır.

- `sql_witness_up` son ölçüm güncelse 1, bağlantı bekleniyorsa, veri gecikmişse veya kaynak durmuşsa 0 olur. Süreç tümüyle durursa Prometheus'un kendi `up` metriğini denetle.
- `sql_witness_events_total`, `transactions_total`, `changed_cells_total` ve `alerts_total` oturum sayaçlarıdır. Tüm adlarda `sql_witness_` ön eki kullanılır.
- `wal_deferred` kısmi WAL kaydı nedeniyle ertelenen bir okuma olduğunda 1 olur.
- `active_rules`, `last_poll_timestamp_seconds`, `poll_duration_seconds` ve `wal_distance_bytes` güncel durumu gösterir.
- `history_samples`, `webhook_pending`, `webhook_retrying` ve `webhook_delivered_total` kalıcı geçmişe bağlıdır. Teslim sayacı aynı geçmişle devam eder.

Örnek PromQL sorgusu son beş dakikadaki saniye başına WAL olay sayısını kaynak bazında verir.

```promql
sum by (source) (rate(sql_witness_events_total[5m]))
```

## Webhook teslimi

`--history demo.sqlite --webhook-env SALES_WEBHOOK_URL` kullan. Sürece bu isimde bir ortam değişkeni ile HTTPS adresi sağla. URL'yi komut satırına veya yapılandırmaya yazma. HTTP yalnızca yerel testlerde `127.0.0.1` için açıktır. Yönlendirme izlenmez.

Eşiği geçen her etki, ölçümle aynı SQLite işleminde teslim kuyruğuna yazılır. WAL onayı yerel kayıt tamamlandıktan sonra verilir. Ayrı bir işçi JSON gövdeli POST isteği gönderir. Gövdede `type=sql-witness.impact`, `schema_version=1`, `id`, `time_ms`, `generation`, `events`, `transactions`, `affected` ve `changed_cells` bulunur. Çoklu izlemede `source` takma adı, kurallar kullanıldığında `alarms` dizisi eklenir. Takma adlarda özel bilgi kullanma. Sorgular, satır değerleri, bağlantı adresleri ve parolalar gönderilmez.

2xx yanıt teslimi tamamlar. Hata veya dört saniyelik zaman aşımında bekleme bir saniyeden başlayarak beş dakikaya kadar artar. Teslim **en az bir kez** denenir. Alıcı tekrarlanan istekleri `Idempotency-Key` başlığıyla ayıklamalıdır. Teslim sırası değişebilir. Süreç durduğunda bekleyen istekler aynı geçmiş ve hedefle yeniden başlatıldığında devam eder. Bekleyen kayıtlar varken hedef değişikliği reddedilir. Kuyruk `--keep` sınırından bağımsızdır. Uzun kesintilerde bekleyen sayısını ve disk alanını izle.

## Birden fazla veritabanı

[Örnek yapılandırmada](examples/pg-monitor.json) her veritabanına kendi kullanıcılarını, parola ortam değişkeni adlarını, yayın ve ayrılmış yuvasını tanımla. `manifest` ve isteğe bağlı `ca` yolları yapılandırma dosyasına göredir. Örnekte `sales` ve `catalog` için iki veritabanı gerekir. Deneme SQL dosyasındaki `sw_test` yuva adını her birinde ilgili `sw_sales` veya `sw_catalog` ile değiştir. Webhook kullanmayacaksan `webhook_env` alanını kaldır.

```sh
target/release/sql-witness pg-monitor --config examples/pg-monitor.json --state-dir monitor-data --ack-wal --dashboard 0 --keep 10000
```

1–16 kaynağın her biri için iki PostgreSQL bağlantısı, ayrı bir `.swtrack` dosyası ve SQLite geçmişi kullanılır. Kaynak adları 1–48 karakter uzunluğunda olmalıdır. Küçük ASCII harfleri, rakamlar, tire ve alt çizgi kullanılabilir. Paneldeki **Veritabanı** seçicisiyle kaynak değiştir. JSON satırlarındaki `source` aynı adı gösterir. Ortak yapılandırma hataları başlangıcı engeller. Çalışırken bir izleyici durursa `kind=error` üretir, diğerleri devam eder. Durmuş bir kaynağın yuvasında WAL birikebilir. Sorunu giderdikten sonra izleyiciyi yeniden başlat.

[Ana sayfa paneli](https://sqlwitness.korayoner.dev/#monitor) yerel denemedeki altı etkiyi her veritabanı için sırayla oynatır. Web sayfası veritabanına veya yerel panele bağlanmaz.

## Yerel doğrulama

[Çoklu izleme raporu](fleet-validation.json) PostgreSQL 16–19 üzerinde iki veritabanını, 503 sonrası yeniden teslimi, kaynakların ayrı çalışmasını ve geçmiş sınırını denetler. Aynı deneyi Chrome ve Node.js kurulu bir ortamda `--watch-ui` yerine `--fleet-test` vererek çalıştırabilirsin. Ana sayfanın örnek verilerini yeniden üretmek için bu deneyin ardından `node scripts/monitor-data.mjs` çalıştır.

[Ölçüm raporu](watch-validation.json) geçici veritabanlarında yapılan sentetik denemelere aittir. `observed_commit_and_poll_ms` yazma istemcisinin başlatılmasından ilk etki çıktısının alınmasına kadar geçen tek bir ölçümdür. Bir üretim gecikmesi garantisi değildir.

```sh
python -B scripts/postgres_test.py target/release/sql-witness --pg-bin "$(pg_config --bindir)" --watch-test
npm ci --ignore-scripts
python -B scripts/postgres_test.py target/release/sql-witness --pg-bin "$(pg_config --bindir)" --watch-ui
python -B scripts/postgres_test.py target/release/sql-witness --pg-bin "$(pg_config --bindir)" --fleet-test
node scripts/build-watch.mjs target/watch-preview.html --fleet
```

Son komut kaydedilen oturumu `target/watch-preview.html` içine yazar. İlk komut Python, OpenSSL ve PostgreSQL araçları gerektirir. İkinci deney için Node.js ve Chrome da gerekir. Test yalnızca kendi geçici veritabanını kullanır. WAL bağlantısını keser, bildirim dizinini erişilemez hale getirir ve izleyiciyi yeniden başlatır. Ardından kalan olayları, bildirimlerin yeniden teslimini ve kimliklerin gizlenmesini denetler.


## Geçmiş sorgusunu doğrula

[Bir günlük örnek geçmiş](history-validation.json) saniyede bir üretilmiş 86.400 sentetik ölçüm içerir. Test bu veriyi doğrudan SQLite içine yazar ve 24 saatlik toplamları bağımsız hesaplamayla karşılaştırır. Geçen süre yalnızca sorgu ve uygulama açılışını kapsar. Bu testin gün uzunluğundaki zaman aralığı, gerçek çalışma süresi ölçümü değildir.

```sh
python -B scripts/history_test.py target/release/sql-witness
```

## Sürekli yük deneyi

[Dayanıklılık raporu](soak-validation.json) sekiz yazıcının geçici bir PostgreSQL kümesinde eşzamanlı çalışmasını kapsar. Test üç kez yalnızca kendi WAL okuyucusunun bağlantısını keser. Geri alınan işlemleri, yeniden başlatma sonrası tekrarları, Prometheus örneklerini ve geçmişin komut satırıyla panelde aynı sonuçları vermesini kontrol eder. Son durumu yeni bir tam hesaplamayla karşılaştırır.

```sh
python -B scripts/postgres_test.py target/release/sql-witness --pg-bin "$(pg_config --bindir)" --soak-seconds 900
```

Rapordaki `executable_sha256` alanı çalıştırılan dosyanın özetidir. Süre 10–86.400 saniye seçilebilir. Son işlem grubu tamamlanana kadar birkaç saniye daha gerekebilir. Prometheus örneğini bağımsız ayrıştırmak için `prometheus-client` kurulu bir Python ortamında deneyden sonra `python -B scripts/check_metrics.py` çalıştır. İzleyicinin çalışması Python gerektirmez.
