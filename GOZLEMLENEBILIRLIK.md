# SQL Witness 0.18.0-dev.2 · Geçmişten etkiye

Bu geliştirme önizlemesi 0.17.0 geçmiş dosyalarını okuyabilir. Deneme için [WAL kurulumundaki](CANLI-IZLEME.md) ayrı test veritabanını, okuma ve çoğaltma rollerini kullan. Çalışan bir izleyiciyle aynı yuvayı paylaşma. Mevcut bir izleyiciyi yükseltirken önce durdur, durum dosyasını ve SQLite geçmişini birlikte yedekle. Aynı dosya yolları, yuva ve gizlilik ayarlarıyla başlat.

## İlk deneme

```sh
sql-witness pg-track --host localhost --database demo --user witness_reader --wal-user witness_wal --publication sw_test_pub --wal-slot sw_test --manifest examples/pg-wal.json --state demo-wal.swtrack --ack-wal --watch --interval-ms 1000 --history demo.sqlite --dashboard 0 --anomaly --min-cells 500
```

Yerel paneli aç. Başlangıçtan sonra en az 12 tam ölçüm boyunca tabloyu değiştirme. Test veritabanında ayrı bir oturumdan şu işlemi uygula.

```sql
UPDATE public.wal_sales SET amount = amount + 1 WHERE id <= 96;
```

Örnek veride 16 takım toplamı ve bir genel toplam değişir. 500 hücrelik sabit eşik aşılmasa bile sıçrama bildirim oluşturur. Bildirimi seçip `totals` düğümüne tıkla. Haritada `public.wal_sales → totals → overview` yolu vurgulanır. `tags` bağımsız kalır. Bir düğümü klavyeyle seçmek için Tab ve Enter kullan. Aynı düğümü tekrar seçerek vurguyu kaldır.

## Geçmiş sorgusu

**Ölçüm geçmişi** bölümünde **Aralık seç** ile dilimleri aç. **Harita** o dilimdeki son bildirimi, bildirim yoksa son hareketi, hareket yoksa son tam ölçümü gösterir. İstediğin zamanı yerel saatle milisaniye hassasiyetinde de girebilirsin. Gösterilen zaman damgası kaydedilen ölçüme aittir. **Son harekete dön** ile canlı görünüme dön.

Komut satırında `--at-ms` için izleyici çıktısındaki `time_ms` veya `pg-history` dilimindeki `inspect_ms` değerini kullan. Aşağıdaki örnek PowerShell ile dosyadaki en son ölçümü seçer.

```powershell
$t = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
.\sql-witness.exe pg-lineage --history demo.sqlite --at-ms $t
.\sql-witness.exe pg-lineage --history demo.sqlite --at-ms $t --node overview --direction upstream
.\sql-witness.exe pg-lineage --history demo.sqlite --at-ms $t --node public.wal_sales --direction downstream
```

- Zaman sınırı dahildir. Son tam ölçüm seçilir. Eşit zaman damgalarında son eklenen kazanır. Ertelenmiş WAL okumaları atlanır. Saklanan ilk ölçümden önceki zaman veya bilinmeyen düğüm hata verir.
- `--node` verilince varsayılan yön `both` olur. `selected_nodes` seçilen yolu, `queries` o yoldaki sorguları içerir. Her sorgunun `inputs` alanı tüm doğrudan girdileri, `sources` alanı kaynak tabloları korur. Üst düzey sayaçlar bütün ölçüme aittir.
- Kayıt, ölçüm anındaki bağımlılıklar ve o turdaki farklarla sınırlıdır. Sıfır değişiklik anlık bir okuma sonucudur. Geçmişteki satır değerleri veya tek bir hücrenin kesin sebebi bu kayıttan çıkarılamaz. Sorgu PostgreSQL'e bağlanmaz.
- `--counts-only` ile saklanan kayıtlarda düğüm isimleri bulunmaz. Geçmiş sorgusuna da bu seçenek verilebilir. `--keep` varsayılan olarak son 10.000 ölçümü tutar.

## Anomali tespiti

`--anomaly` isteğe bağlıdır ve `--history` gerektirir. Her kaynak için son 60 geçerli ölçüm tutulur. İlk 12 örnekten sonra güncel değer önceki örneklerin medyanı ve medyandan mutlak sapmalarının medyanı (MAD) ile karşılaştırılır. Eşik, medyana şu üç değerin en büyüğü eklenip yukarı yuvarlanarak hesaplanır.

- 6 × 1,4826 × MAD
- Medyanın yarısı
- Metrik için asgari artış (10 olay, 5 hücre, 100 ms veya 1 MiB WAL mesafesi)

Yalnızca yukarı yönlü sıçramalar izlenir. Süre, ölçümün yerel kayıttan önceki kısmıdır. İlk ölçüm, bağlantı denemeleri ve ertelenmiş okumalar modele katılmaz. Model ölçümle birlikte kaydedilir ve yeniden başlatmada devam eder. Veri toplama sıklığını değiştirmek ölçümlerin dağılımını etkileyebilir. İzleyiciyi anomali seçeneği kapalı olarak çalıştırmak modeli sıfırlar.

Bir metrik eşiğe ulaştığında bir kez bildirim verir. Yeniden bildirim için önce eşiğin altına inmelidir. Açıkça tanımlanan `--rules` veya `--min-cells` ayrıca bildirim üretebilir. `anomaly.hits` gözlemi, medyanı, MAD değerini, eşiği ve yeni bir sıçrama olup olmadığını gösterir.

### Alarmı açıklama

Anomali içeren ölçümlerde `explanation.summary` olası nedeni açıklar. `signals` her metriğin medyandan ne kadar yükseldiğini, `ranked_queries` sorguları değişen hücre sayısına göre ve sütunlarıyla birlikte gösterir. Aday tablolar, o turda değişen tablolar ile etkilenen sorguların kaynaklarının kesişiminden gelir. Panelde bir sorgu adını seçerek yolunu vurgula.

Örnekte 96 yazma olayı 16 takım toplamını ve bir genel toplamı değiştirir. Tek aday satış tablosudur. Birden çok adayda hücreleri tablolar arasında bölüştürmeyiz. Sorgu tanımı değişmişse veya eldeki kanıt yetersizse açıklama bunu belirtir. Bu gözlem belirli bir satır için nedensellik kanıtı sağlamaz. Gizli ölçümlerde ve gizli geçmiş sorgularında açıklama isim içermez.

## Karşılaştırma

Ölçüm geçmişinde bir aralık aç. **Önceki zaman** ve **Ölçüm zamanı** alanları ilk ve son kaydı gösterir. Tarihleri değiştirip **İki zamanı karşılaştır** düğmesine bas. **Önce** görünümünde kaldırılan bağlantılar kesikli çizgiyle, **Sonra** görünümünde eklenenler kalın yeşil çizgiyle gösterilir. Liste her iki yöndeki değişiklikleri de adlarıyla verir.

```powershell
$son = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
$ilk = $son - 60000
.\sql-witness.exe pg-lineage --history demo.sqlite --compare-ms $ilk --at-ms $son
```

- İki zaman aynı geçmiş dosyasından, tek okuma işlemiyle alınır. İki sınır için de belirtilen anda veya öncesinde tam bir ölçüm saklanmış olmalıdır. Önceki zaman daha erken olmalıdır. İki sınır aynı ölçüme denk gelebilir.
- `before` ve `after` gerçek ölçüm zamanlarını, `changes.added` ve `changes.removed` eklenen veya kaldırılan düğümleri ve doğrudan bağlantıları içerir. Her bağlantı `[girdi, sorgu]` sırasındadır. `retained_edges` iki ölçümde de görülen bağlantı sayısıdır. Bir adı değiştirmek eski düğümün kaldırılıp yenisinin eklenmesi olarak görünür.
- Karşılaştırma yalnız iki uçtaki yapıyı inceler. Arada geçici olarak değişip geri dönen bağlantılar, aynı girdilerle farklı hesap yapan SQL metinleri ve dönem boyunca biriken hücre farkları kapsam dışıdır. Hücre sayıları her ölçümün kendi turuna aittir.
- Tam grafiği karşılaştırmak için `--node`, `--direction` ve `--counts-only` seçeneklerini çıkar. İsimleri saklanmamış ölçümlerde harita üretilemez.

## Grafana

1. [Prometheus kurulumuyla](CANLI-IZLEME.md#prometheus) izleyicinin yerel `metrics` adresini topla. Yeniden başlatmada oturuma özel yolu güncelle. Grafana'ya Prometheus veri kaynağını ekle.
2. [Pano JSON dosyasını](web/sql-witness-grafana.json) indir. Grafana'da **Dashboards → New → Import** üzerinden dosyayı yükle. [İçe aktarma kılavuzu](https://grafana.com/docs/grafana/latest/visualizations/dashboards/build-dashboards/import-dashboards/).
3. **Prometheus** listesinden veri kaynağını ve **Source** listesinden izleyici takma adını seç. Pano, kaynak başına sağlık, WAL mesafesi, olay ve hücre hızları, ölçüm süresi, alarmlar, webhook ve OTLP teslimini içeren 10 panel sunar. Kaynak adları ve Prometheus hedefleri dışında sorgu veya tablo adları metrik etiketi olarak kullanılmaz.

| Ek metrik | Anlamı |
| --- | --- |
| `sql_witness_anomalies_total` | Oturumda en az bir yeni sıçrama görülen ölçüm sayısı. Aynı turdaki iki sıçrama bir kez sayılır. |
| `sql_witness_anomaly_signals` | Son ölçümde eşik üstündeki metrik sayısı. Ertelenen okumada veya algılama kapalıyken yayımlanmaz. |
| `sql_witness_otlp_pending` | Gönderim bekleyen iz sayısı |
| `sql_witness_otlp_sent_total` | Geçmiş dosyasında teslim edildiği doğrulanan iz sayısı |
| `sql_witness_otlp_dropped_total` | Kalıcı olarak reddedilen, gönderilemeyen veya kapasite nedeniyle atlanan iz sayısı |

OTLP serileri yalnız aktarım açıkken görünür. Hız ve artış sorguları için en az iki Prometheus örneği gerekir. Aralıklı artışlar Prometheus tahminleridir. Kesin ölçüm ayrıntıları için yerel geçmişe bak.

## OpenTelemetry

İzleri göndermek için alıcının tam adresini bir ortam değişkenine koy. İzleme komutuna `--otlp-env SW_TRACE` ekle. Yerel bir OTLP/HTTP alıcısı için PowerShell örneği aşağıdadır.

```powershell
$env:SW_TRACE = 'http://127.0.0.1:4318/v1/traces'
```

Çoklu izlemede [kaynak yapılandırmasına](examples/pg-monitor.json) veritabanı başına `"anomaly": true` ve `"otlp_env": "SW_TRACE"` eklenebilir. Aktarım varsayılan olarak kapalıdır. Uzak alıcılarda HTTPS gerekir. Yönlendirmeler izlenmez. Özel yetkilendirme başlıkları gereken ortamlarda yerel Collector kullan.

- [OTLP/HTTP JSON](https://opentelemetry.io/docs/specs/otlp/) ile başlangıç, değişiklik ve etki ölçümleri birer `sqlwitness.wal.poll` span'ı olarak gönderilir. Sorgu sonuçları ve sıçramalar ölçümün bitişinde olay olarak yer alır. Sorgu başına süre üretilmez. Prometheus metrikleri mevcut yerel uçta kalır.
- Kaynak takma adı ve varsa sorgu adları izlerde bulunur. Sorgu adlarını da gizlemek için izlemeyi `--counts-only` ile başlat. SQL metni, satır değerleri, tablo isimleri, WAL konumu ve bağlantı bilgileri aktarılmaz.
- Webhook ve iz teslimi ayrı iş parçacıklarında yürür. SQLite her kaynak için 2.048 bekleyen iz tutar. Kuyruk dolarsa yeni iz atılır. Bağlantı hataları ile 429, 502, 503 ve 504 yanıtlarında en çok sekiz kez artan beklemeyle aynı iz kimliği kullanılır. Sayısal `Retry-After` 1–3.600 saniyeye sınırlandırılır. Yanıt kaybında alıcı aynı izi tekrar görebilir.
- Alıcı `200` ve JSON başarı gövdesi (örneğin `{}`) dönmelidir. Reddedilen, geçersiz yanıt alan veya deneme hakkını tüketen izler kayıp sayılır. Panel ve `history.otlp` gönderilen, bekleyen ve kaybedilen izleri gösterir. Aktarımı kapatmak bekleyen izleri duraklatır. Hedef değiştirmeden önce eski hedefte kuyruğu boşalt.

## Tekrarlanabilir doğrulama

```sh
python -B scripts/history_test.py target/release/sql-witness
python -B scripts/postgres_test.py target/release/sql-witness --pg-bin /path/to/pg/bin --observe-test
```

İkinci komut geçici PostgreSQL ve yerel bir HTTP alıcısı açar. Eski bir ikiliyle geçmişi başlatmak için `--upgrade-from` ekle. Python ortamında `opentelemetry-proto` bulunursa gönderilen gövde ayrıca Protobuf şemasına göre okunur.

Karşılaştırma ve tarayıcı testi için `--observe-test --watch-ui` kullan. Bu testten sonra `python -B scripts/grafana_test.py` ile yakalanan metrikler yerel Prometheus üzerinden Grafana'ya aktarılır. Test, yerelde `nginx:1.28-alpine`, `prom/prometheus:v3.9.1` ve `grafana/grafana:12.3.2` Docker imajları gerektirir. İçe aktarılan 10 panelin 15 sorgusu test edilir. Ana sayfa örneği `--fleet-test` ve `--observe-test` kayıtlarından `node scripts/monitor-data.mjs` ile üretilir.
