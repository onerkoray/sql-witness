# SQL Witness 0.17.0 · Canlı veri kökeni

[Kararlı sürüm](https://github.com/onerkoray/sql-witness/releases/tag/v0.17.0) · [Paneli dene](https://sqlwitness.korayoner.dev/#monitor) · [Kurulum](CANLI-IZLEME.md) · [OSS dizini](https://oss.korayoner.dev/#sqlwitness)

## Yenilikler

- PostgreSQL 16–19 üzerinde `pg-track --watch` ile sürekli WAL takibi ve `pg-monitor` ile tek panelde 16 kaynağa kadar izleme. Her kaynağın ayrı okuma bağlantıları, yuvası ve durum dosyası vardır.
- SQLite geçmişini yerel panelde tarihe göre süzme ve `pg-history` ile salt okunur zaman dilimi raporu. Kaynak başına varsayılan 10.000 ölçüm tutulur.
- Değişen hücreler, olay yoğunluğu, ölçüm süresi ve WAL mesafesi için [alarm kuralları](examples/pg-alarms.json). Ardışık eşleşme, hareketli ortalamaya göre sıçrama ve yeniden bildirim beklemesi birlikte kullanılabilir.
- Dosya ve tarayıcı bildirimleri, kalıcı webhook kuyruğu, yeniden deneme ve `Idempotency-Key`. Webhook alıcısı yinelenen istekleri bu anahtarla ayıklamalıdır.
- Yerel panelden Prometheus metrikleri. Okuma ertelendiğinde `wal_deferred` alanı bunu gösterir. İzleyici okunmamış kayıtlara onay göndermez.

## 0.16.0’dan geçiş

Eski uygulamayı, sorgu tanımlarını ve durum dosyalarını sakla. Önce [deneme kurulumunu](IZLEME.md#wal) ayrı bir veritabanında ve yeni bir yuvada doğrula. Mevcut tek seferlik komutlar desteklenir. Sürekli takibe geçişte eski tüketiciyi durdur. Aynı yuvayı eşzamanlı iki sürece verme. İlk çalıştırmada bazı sorgular yeniden hesaplanabilir.

`--ack-wal` yalnızca izleyici için ayrılmış yuvada kullanılmalıdır. Durum dosyası, geçmiş ve varsa geleneksel dosya bildirimi kaydedildikten sonra onay gönderilir. Uzak webhook yanıtı beklenmez. Bekleyen bildirimleri silmeden aynı geçmiş ve hedefle devam et. Kullanılmayan yuvalar diskte WAL tutabilir. `--keep` yalnızca ölçüm geçmişini sınırlar.

Geri dönüşte önce bildirim kuyruğunu denetle ve yeni tüketiciyi durdur. [0.16.0 paketini](https://github.com/onerkoray/sql-witness/releases/tag/v0.16.0) ayrı dizine aç. İlerlemiş bir yuva ile eski bir kontrol noktasını eşleştirme. Yeni bir yuva ve yeni durum dosyası ile tam başlangıç ölçümü al. Bu işlem önceki olay geçmişini yeniden oluşturmaz. Önceki paket temiz bir PostgreSQL 19 kümesinde 64.000 olayla sınandı.

## Doğrulama ve sınırlar

- [Geçmiş testi](history-validation.json) bir günlük sentetik veride 86.400 örnekten üretilen 24 saatlik dilimi bağımsız hesaplamayla karşılaştırır.
- [Çoklu veritabanı deneyi](fleet-validation.json) geçmiş aralığını, alarmların yeniden başlatma sonrasında korunmasını, kaynakların bağımsız çalışmasını ve yerel webhook teslimini sınar.
- [İzleyici deneyi](watch-validation.json) ve [eşzamanlı yazma raporu](wal-validation.json) PostgreSQL işlemlerinin, geri almaların ve tekrar okumaların davranışını kaydeder.
- [Dayanıklılık raporu](soak-validation.json) sekiz yazıcılı yerel PostgreSQL denemesinin süresini, olay sayısını, üç zorunlu bağlantı kesintisini, en uzun ve yüzde 95’lik dilimdeki ölçüm sürelerini içerir. Panel ve komut satırı aynı ölçümleri göstermelidir. Rapordaki `executable_sha256` değeri Windows paketindeki uygulamanın özetiyle eşleştirilir.
- İzleyici tur başına net sonuç değişimini ölçer. Aynı tur içinde geri alınan veya birbirini götüren değişiklikler ayrı hücre bildirimleri üretmeyebilir. WAL mesafesi doğrudan satır sayısını vermez.
- Ana sayfa kaydedilmiş örnekleri kullanır. Uygulamanın yerel paneli kendi kaynaklarından güncellenir. Gerçek üretim pilotu, günler süren kesintisiz çalışma ve bağımsız güvenlik incelemesi bu yerel doğrulamanın kapsamı dışındadır.

Windows x64 paketi imzasızdır. İndirdiğin ZIP dosyasının SHA-256 özetini aynı sürümdeki `SHA256SUMS.txt` ile karşılaştır. Kaynak kodunun lisansı [MIT](LICENSE) olarak devam eder.
