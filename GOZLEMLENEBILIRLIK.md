# SQL Witness 0.18.0-dev.1 · Geçmişten etkiye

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
