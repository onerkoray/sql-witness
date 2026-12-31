# SQL Witness 0.17.0 · Canlı veri kökeni

Bu geliştirme dalında `pg-track --watch` PostgreSQL 16–19 üzerinde iki TLS bağlantısını açık tutar. Bir bağlantı `pgoutput` değişikliklerini, diğeri salt okunur bir anlık görüntü içinde bağımlı sorguları okur. Her tur bitince varsayılan olarak bir saniye bekler. Uçtan uca gecikme WAL'ın diske yazılmasına, ölçüm süresine, bekleme aralığına ve panelin yenileme süresine bağlıdır.

[Çevrimdışı panel örneği](SQL-Witness-Watch.html) PostgreSQL 19 denemesindeki gerçek ölçümleri içerir. HTML dosyasını indirip tarayıcıda aç. Bir bildirime tıklayarak o andaki sorguların durumunu karşılaştır.

## İlk çalıştırma

1. `cargo build --locked --release` ile bu dalı derle. Windows GNU derlemesinde yürütülebilir dosya `target/windows/release/sql-witness.exe` altındadır.
2. [WAL kurulumunu](IZLEME.md#wal) boş bir deneme veritabanında uygula. [Örnek kurulum](examples/pg-wal.sql) iki küçük tablo, yayın ve özel bir yuva oluşturur. Her izleyici için ayrı yuva ve kalıcı bir durum dosyası gerekir. Sorgu ve çoğaltma rollerinin parolalarını sırasıyla `SQL_WITNESS_PGPASSWORD` ve `SQL_WITNESS_WAL_PASSWORD` üzerinden ver.
3. Aşağıdaki komutu çalıştır. Yerel sunucu özel bir sertifika otoritesi kullanıyorsa `--ca kurum.pem` ekle.

```sh
target/release/sql-witness pg-track --host localhost --database demo --user witness_reader --wal-user witness_wal --publication sw_test_pub --wal-slot sw_test --manifest examples/pg-wal.json --state demo-wal.swtrack --ack-wal --watch --interval-ms 1000 --min-cells 1 --alerts bildirimler --dashboard 0
```

Terminalin hata akışına yazılan `http://127.0.0.1:…` adresini aç. Bu adres rastgele bir erişim yolu içerir. Paylaşma ve dış ağlara yönlendirme. Paneli kapatmak veya duraklatmak izleyiciyi durdurmaz. İzleyiciyi sonlandırmak için Ctrl+C kullan. Sonraki çalıştırmada aynı durum dosyası ve bildirim diziniyle devam et. Sorgu tanımları başlangıçta yüklenir. Değiştirdiğinde süreci yeniden başlat.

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

Bildirimleri tüketmek için `alert=true` olan satırları seç veya `--alerts` dizinindeki `impact-*.json` dosyalarını izle. Tarayıcı bildirimleri panelde kullanıcı izniyle açılır ve yalnızca sayfa açıkken çalışır. Paneldeki geçmiş geçicidir. Kalıcı teslim için bildirim dizinini kullan. Dosyalar otomatik silinmez. Oturum kesintilerinde terminal ve tarayıcı bildirimleri kaçabilir.

İzleyici önce sonuçlarla bekleyen bildirimi aynı yerel duruma kaydeder. Bildirim dosyası oluşturulup doğrulandıktan sonra bekleyen kayıt temizlenir ve yuva ilerletilir. Teslim başarısızsa izleyici hata kodu 2 ile durur. Dizini düzeltip aynı komutla tekrar çalıştır. Aynı içerik için aynı dosya adı kullanılır. Bekleyen bildirim varken tek seferlik komutla devam edilemez. Her zaman süreç başına tek durum dosyası ve özel bir yuva kullan.

## Sınırlar

- Ölçümler net farkı verir. İki ölçüm arasında değişip eski haline dönen değerler ayrı etki bildirimleri üretmez. Değişen tabloya bağlı sorgular tam olarak yeniden hesaplanır. WAL satırı ile sonuç hücresi arasındaki nedensellik ayrıca sınanmalıdır.
- Sürekli izleyici her turda [diske yazılmış WAL sınırına](https://www.postgresql.org/docs/16/functions-admin.html) kadar ilerler. Eşzamansız tamamlanan işlemlerin WAL olayları sonraki tura kalabilir. Yeniden çalıştırılan sorgular o anki görünür sonuçları okur.
- Uzun duraklamalar ve yayında işlem olmaması WAL birikimine neden olabilir. `restart_lsn`, `confirmed_flush_lsn`, `wal_status` ve boş diski izle. Deneme sonunda yuvayı [kurulum kılavuzundaki](IZLEME.md#wal) talimata göre kaldır. Bu komut sunucuda otomatik yuva oluşturmaz veya silmez.
- `--show-keys`, `--html` ve hata eşiğiyle çalışan `--fail-on` seçenekleri sürekli modda kullanılamaz. Panel sorgu, tablo ve sütun adları içerebilir. Yalnızca güvenilir cihazda kullan.

## Yerel doğrulama

[Ölçüm raporu](watch-validation.json) geçici veritabanlarında yapılan sentetik denemelere aittir. `observed_commit_and_poll_ms` yazma istemcisinin başlatılmasından ilk etki çıktısının alınmasına kadar geçen tek bir ölçümdür. Bir üretim gecikmesi garantisi değildir.

```sh
python -B scripts/postgres_test.py target/release/sql-witness --pg-bin "$(pg_config --bindir)" --watch-test
npm ci --ignore-scripts
python -B scripts/postgres_test.py target/release/sql-witness --pg-bin "$(pg_config --bindir)" --watch-ui
node scripts/build-watch.mjs
```

Son komut kaydedilen oturumu `target/watch-preview.html` içine yazar. İlk komut Python, OpenSSL ve PostgreSQL araçları gerektirir. İkinci deney için Node.js ve Chrome da gerekir. Test yalnızca kendi geçici veritabanını kullanır. WAL bağlantısını keser, bildirim dizinini erişilemez hale getirir ve izleyiciyi yeniden başlatır. Ardından kalan olayları, bildirimlerin yeniden teslimini ve kimliklerin gizlenmesini denetler.
