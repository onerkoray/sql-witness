# Artımlı veri kökeni ve sorgular arası etki

SQL Witness 0.16.0-dev.2 · SQLite ve PostgreSQL · [Örnek sorgular](examples/track.json) · [Yerel ölçümler](tracking-validation.json)

Bir siparişin tutarı değiştiğinde hangi raporların yeniden hesaplanması gerekir? Hangi sonuçlar gerçekten değişir? `track` bu iki soruyu ayrı cevaplar. Bir sorgunun bir tabloya bağlı olması, her kaydın sonuç üzerinde etkisi olduğunu göstermez.

## Dört sorguyla dene

Proje kökünde geliştirme sürümünü derle. Aşağıdaki örnek SQLite komut satırını ve yeni bir dosya adını kullanır. Windows'ta çalıştırılabilir dosyanın sonuna `.exe` ekleyebilirsin.

```sh
cargo build --release --locked
sqlite3 demo.sqlite ".read examples/orders.sql"
target/release/sql-witness track --db demo.sqlite --manifest examples/track.json --state demo.swtrack
target/release/sql-witness track --db demo.sqlite --manifest examples/track.json --state demo.swtrack
```

İlk çalıştırmada dört sorgunun başlangıç sonuçları kaydedilir. İkinci çalıştırmada veri ve SQL aynıysa `executed=0`, `reused=4` görürsün. Yalnızca bu örnek için oluşturduğun veritabanında bir siparişi değiştir.

```sh
sqlite3 demo.sqlite "UPDATE orders SET amount=711 WHERE id=102"
target/release/sql-witness track --db demo.sqlite --manifest examples/track.json --state demo.swtrack --html update.html
```

| Sorgu | Girdi | Gözlenen sonuç |
| --- | --- | --- |
| amounts | orders | 102 numaralı siparişin amount değeri değişti |
| regional | amounts | TR bölgesinin sales toplamı değişti |
| overview | regional | total değişti, regions aynı kaldı |
| tags | labels | Önceki sonuç yeniden kullanıldı |

Rapor iki ölçüm arasındaki farkı gösterir. Bu aralıkta birden çok değişiklik yapıldıysa tek tek hangisinin farkı oluşturduğunu kanıtlamaz. Aynı tablo değiştiği halde sorgu sonucu sabit kalırsa durum `unchanged` olur. `reused` ise sorgu sonucunun yeniden hesaplanmadığını belirtir.

## Tek kaydı sınamak

```sh
target/release/sql-witness track --db demo.sqlite --manifest examples/track.json --source 'orders=[102]' --show-keys --html impact.html
```

Komut yalnızca özel bellek kopyasında 102 numaralı kaydı çıkarır. İlgili sorguları müdahaleden önce ve sonra ölçer. İlk sorguda iki veri hücresi kaybolur, bölgesel toplam ve sipariş sayısı değişir, son sorguda genel toplam değişir. Sonuç üç sorguda beş hücredir. `labels` dalı `unrelated` olarak işaretlenir. 101 numaralı siparişi çıkarmak ise yabancı anahtar ihlali yaratır. Bu durumda araç sonuç üretmeden durur.

HTML dosyasında bir sorgu seç. Soldaki girdi veya sağdaki bağlı sorgu ile zincirde ilerle. Ortadaki düğme ilgili bulguyu açar. Dar ekranlarda akış yukarıdan aşağıya ilerler. HTML çevrimdışı çalışır ve mevcut dosyayı değiştirmez.

## Sorgu ve durum sözleşmesi

- JSON içindeki `queries` dizisi, bağımlılık sırasıyla 1–128 adet `name`, `sql`, `key` tanımı içerir. Her ad benzersiz olmalı. Sonraki sorgular önceki adları geçici SQLite görünümleri olarak kullanabilir. Mevcut tablo veya görünüm adlarıyla çakışma, ileri başvuru, döngü, parametre ve yazma işlemi reddedilir. Normal SQLite tabloları ve kararlı, tek ifadeli SELECT sorguları kullan.
- Her satırın `key` alanları benzersiz bir metin veya tamsayı dizisi oluşturmalı. Sonuç sütunlarının adları benzersiz olmalı. NULL veri hücresine izin verilir. Anahtar değişimi bir silme ve bir ekleme olarak sayılır. `changed_cells` anahtar dışındaki değişen, eklenen ve kaybolan hücrelerin toplamıdır. `--limit` yalnızca sorgu başına gösterilen örnekleri sınırlar. `--max-rows` her sorgu için varsayılan olarak bir milyon sonuç satırıdır.
- `inputs` SQLite'ın bildirdiği girdileri, `sources` alttaki kaynak tabloları gösterir. SQLite bazı ifadelerde genişletilmiş okumaları da bildirir. Bu durumda aynı temel tablo hem ara sorgunun hem de onu kullanan sorgunun girdisi olarak görünebilir. Görünüm bağlamı da denetlenir. `COUNT(*)` gibi ifadeler için üst sorgu tanımı değiştiğinde alt sonuçlar yeniden ölçülür. Şema, uygulama veya SQLite sürümü değişimi de yeniden hesaplamaya yol açabilir.
- Artımlılık sorgu düzeyindedir. Tek bir okuma işlemi içinde her kaynak tablonun bütün satırları türleri ve erişilebilir satır kimliğiyle birlikte taranır. İçerik özeti değiştiğinde o tabloya bağlı tüm sorgular yeniden değerlendirilir. Bir güncelleme için yalnızca değişen satırı okuyan bir günlük kullanılmaz. Büyük sonuçlar için bellek ve durum dosyası maliyeti sonuç hücresi sayısıyla artar.
- `--state` dosyası kayıt anahtarlarının ve hücrelerin SHA-256 özetlerini, bağımlılık adlarını ve sürüm bilgisini tutar. SQL metni ve ham hücre değerleri kaydedilmez. Özetler şifreleme sağlamaz. Düşük çeşitlilikteki veriler tahmin edilebilir. Durumu özel bir dizinde sakla. Dosya bütünlük kontrolü kazara bozulmayı yakalar. Kaynağı güvenilir olmayan durum dosyasını kullanma.
- Her veri kümesi için ayrı bir durum yolu seç. Yazıcılar aynı dizindeki `.lock` dosyasıyla sıralanır. Başarısız sorgu, hatalı durum veya rapor çakışması ölçümü ilerletmez. İlk kayıt sabit bağlantı, sonraki kayıtlar aynı dizinde dosya değiştirme desteği gerektirir. Başarılı bir ölçüm `--fail-on` sonucundan bağımsız olarak yeni başlangıç olur.
- `--source` ve `--state` ayrı çalışma biçimleridir. Müdahale için tetikleyicisiz tablo ve türleri eşleşen tam birincil anahtar gerekir. SQLite kopyası en fazla 128 MiB olabilir. JSON varsayılan olarak kayıt kimliklerini içermez. `--show-keys` yalnızca erişilebilir anahtarları gösterir. Geçmişten silinmiş bir satırın anahtarı özetten geri getirilemez. `--counts-only` ayrıntıları ve hata içeriğini gizler.
- `--fail-on any` değişen sonuç veya sorgu tanımı, eklenen ya da kaldırılan sorgu için 1 döndürür. `--fail-on lineage` ayrıca sonuç sabitken kaynak tablosu değişiminde de 1 döndürür. İlk ölçümde karşılaştırma yoktur. Değerlendirme hataları 2 döndürür.

## Milyonluk aday havuzu

```sh
target/release/sql-witness audit --db ledger.sqlite --before examples/screen-before.sql --after examples/screen-after.sql --key id --lineage --focus '[1]' --column total --explain --candidate-pool 2000000 --trace-rows 10 --screen-budget 127 --depth 1 --worlds 1 --explain-budget 175 --scan-workers 4 --timeout-seconds 600
```

Komut `ledger(seq INTEGER PRIMARY KEY, marked INTEGER NOT NULL)` tablosu bekler. Aşağıdaki test bu tablo ve verileri geçici bir dizinde oluşturur. Adaylar tamsayı dizilerinde tutulur. Kesintisiz anahtarlar aralıklarla, seyrek anahtarlar en fazla 256 bağlı parametreyle çıkarılır. Kayıt açıklamaları daraltmadan sonra oluşturulur.

262.144 üstü havuzlar tek, tetikleyicisiz SQLite tablosunda tek tamsayı birincil anahtar gerektirir. Üst sınır 4.194.304'tür. Bu yolda `--vary` kullanılamaz. SQLite kopyası başına 128 MiB sınırı sürer. Zaman sınırı varsayılan 60 saniyedir. Uzun deneyler için `audit --timeout-seconds` ile 1–1800 saniye seçilebilir. Genel SQLite yolu 262.144 adayla sınırlıdır. Yeni `track` komutu SQLite içindir.

**Kapsam**

Grup deneyleri etkileşimleri kaçırabilir. En küçük küme iddiası, yalnızca seçilmiş en fazla 16 kayıt ve tamamlanan deneyler için geçerlidir. Ölçülen etki seçilen sorgulara, veriye ve kayıt çıkarma işlemine bağlıdır.

## Yerel sonuçlar

| SQLite adayı | Tek işçi | Dört işçi | Bilinen üç kayıt |
| ---: | ---: | ---: | --- |
| 2.000.000 | 91,76 sn | 33,18 sn | 400000, 1000001, 1999997 |
| 4.194.304 | 195,30 sn | 71,19 sn | 838860, 2097153, 4194301 |

Her iki deneyde de 127 grup deneyiyle 10 aday seçildi. 175 alt küme incelendi ve üçlü çözüm yeniden oynatılarak doğrulandı. 256 örnek sıralama için ayrıca 620 alt küme ölçüldü.

İki milyon satışın ilk ölçümü 5,02 saniye, veri değişmeden tekrar kontrolü 0,37 saniye sürdü. Tek satış değiştiğinde üç sorgu yeniden hesaplandı, bir sorgu önceki sonucu kullandı. Toplam üç veri hücresi değişti.

## Yeniden üretim

```sh
python -B scripts/track_test.py target/release/sql-witness
python -B scripts/track_scale.py target/release/sql-witness --size 2000000
python -B scripts/parallel_test.py target/release/sql-witness --size 2000000
python -B scripts/parallel_test.py target/release/sql-witness --size 4194304
```

[Ölçüm dosyası](tracking-validation.json) yerel Windows makinesinde tek tekrarlı sentetik deneyleri içerir. Paralel test seri ve dört işçili tam JSON sonuçlarını işçi sayısı alanı dışında karşılaştırır, üç bilinen kaydı denetler ve kaynak dosyasının aynı kaldığını doğrular. Artımlı test iki milyon satış satırını 128 bölgeye, sekiz takıma ve bir genel toplama indirger. Bağımsız dizin sorgusu ayrı bir tablo okur. Süreler başlatma ve sonuç üretimini içerir. Üretim için gecikme garantisi vermez.

## PostgreSQL

`pg-track` aynı TLS, kullanıcı ve veritabanı seçeneklerini `postgres` komutuyla paylaşır. İstemci salt okunur bir REPEATABLE READ işlemi açar. Bu geliştirme sürümünde artımlı takip, tablolara kurulan işlem günlüğüne dayanır. PostgreSQL sunucusunun WAL akışına veya bir çoğaltma yuvasına ihtiyaç duymaz.

### Kurulum ve ilk ölçüm

[Örnek günlük](examples/pg-journal.sql) kurulumunu yalnızca boş bir deneme veritabanında, [örnek tablolar](examples/orders.sql) ve SELECT yetkili `witness_reader` rolü hazırken güvenilir bir şema sahibi olarak bir kez uygula. Dosya şema, iki tablo, bir tetikleyici işlevi ve iki tetikleyici oluşturur. Başka tablolarda kullanmak için tablo adlarını, rolü ve yetkileri gözden geçir. CLI bu kurulumu otomatik yapmaz. Okuyucunun yazma yetkisine ihtiyacı yoktur.

Parolayı bağlantı metnine ekleme. Gerekirse `SQL_WITNESS_PGPASSWORD` ortam değişkenini kullan. Özel sertifika kökü kullanıyorsan `--ca root.pem` ekle.

```sh
target/release/sql-witness pg-track --host localhost --database demo --user witness_reader --manifest examples/pg-track.json --state sales.swtrack
```

İlk çalıştırma başlangıç sonuçlarını ve günlük konumunu birlikte kaydeder. [Örnek akış](examples/pg-track.json) doğrudan tablo isimlerini şema adıyla yazar. Önceki sorguların isimleri şemasızdır. Her düğümü bağımlılıklarından sonra tanımla. PostgreSQL `numeric` sonuçlarını desteklenen uygun bir türe açıkça dönüştür. Örnekte tutarlar tamsayıdır.

Örnek veritabanında ayrı yazıcı oturumunda `UPDATE public.orders SET amount=711 WHERE id=102;` çalıştır ve işlemi tamamla. Aynı komutu aynı durum yoluyla yeniden çalıştır. İstersen yeni dosya adıyla `--html change.html` ekle. Beklenen değerler `events=1`, `executed=3`, `reused=1`, `affected=3`, `changed_cells=3` olur. Aynı değeri tekrar yazarsan olay ve hesaplama sayıları aynı kalır, değişen hücre sayısı sıfıra iner. `--fail-on lineage` bu yazmayı bildirir, `--fail-on any` aynı sonuçta başarılı olur.

### Günlük ve tutarlılık

- Her INSERT, UPDATE, DELETE ve TRUNCATE ifadesi tablo başına bir olay üretir. Olay sayısı değişen satır sayısını göstermez. Sıfır satıra dokunan ifadeler de kaydedilebilir. Günlükte sıra, tablo kimliği ve işlem türü tutulur. Satır içerikleri tutulmaz.
- Yazıcı, tetikleyici içinde tek bir sayaç satırını günceller. Sayaç ve olay yazıcının işlemiyle birlikte kaydedilir veya geri alınır. Böylece geç tamamlanan bir işlemin daha düşük sırayla gözden kaçması önlenir. Bu tasarım izlenen yazıcıları işlem sonuna kadar sıraya sokar. Uzun işlemler ve yüksek yazma yükü için bekleme maliyetini kendi ortamında ölç.
- Okuyucu son başarılı konumdan yeni sınıra kadar olayları tablolara göre gruplar. İlgili sorguları tüm sonuçlarıyla yeniden çalıştırır. Değişmeyen dalların önceki özetlerini kullanır. Günlük takibi için kaynak tablonun tamamını özetlemez. Aynı konum ve sonuçlar tek yerel dosyada tutulur.
- Atlanmış olay, geri giden sayaç, değişen akış kimliği, eksik tetikleyici, okuma hatası veya bozuk durum dosyası kontrolü durdurur. Önceki durum korunur. Günlükten eski olayları kaldırmadan önce tüm okuyucuların o konumu geçtiğinden emin ol. Geçmiş kaybolduysa yeni bir durum yoluyla başlangıç ölçümü yap. Geri yüklenen veya kopyalanan veritabanları için yeni bir akış kimliği ve durum dosyası kullan.
- Normal, kalıcı, kalıtımsız ve satır güvenliği politikası etkin olmayan tablolar desteklenir. Bu sürüm bölümleme, görünümler ve özel işlevlerle saklı bağımlılıklar için önbellek doğruluğu vaat etmez. Yalnız kararlı, açık bağımlılıklı sorgular kullan. Tetikleyici atlayan replikasyon yazmaları, denetimsiz şema değişiklikleri ve günlük tablosunun dışarıdan düzenlenmesi bu sözleşmenin dışındadır. Böyle bir değişiklikten sonra yeni başlangıç al.

### Büyük PostgreSQL havuzları

Tek bir normal tablo ve tek tamsayı birincil anahtarla `postgres --candidate-pool` üst sınırı 4.194.304'tür. Birden çok tablo veya bileşik anahtar için genel yol 262.144 adayla sınırlıdır. Adaylar akış halinde okunur. Ardışık anahtarlar bağlı aralıklarla, diğerleri bağlı bir tamsayı dizisiyle dışlanır. İşçiler aynı dışa aktarılmış anlık görüntüyü kullanır. Kaynak veritabanında deneme amacıyla DELETE yapılmaz. Bellek tüketimi aday sayısıyla artar.

[Ölçümler](web/impact-validation.json) PostgreSQL 19.0 üzerinde iki milyon sentetik aday için tek işçiyle 34,31 saniye ve dört işçiyle 22,77 saniye gösterir. İki çalıştırma 143 grup deneyiyle altı kayıt seçti. 41 alt küme değerlendirildi. Seçilen altı kayıt içinde 400000, 1000001 ve 1999997 birlikte farkı kapattı. Seri ve paralel JSON sonuçları işçi sayısı dışında aynıydı. Deneyin bütçesi SQLite testinden farklıdır.

İki milyon siparişli ayrı günlük deneyinde ilk ölçüm 817 ms, olay yokken yeniden kontrol 100 ms, tek tutar güncellemesi 708 ms sürdü. Bunlar Windows üzerindeki tek koşuluk yerel sürelerdir. Üretim ortamı veya eşzamanlı yoğun yazma ölçümü yapılmadı.

PostgreSQL araçları, OpenSSL ve Python 3.10+ ile aşağıdaki komutlar geçici bir yerel küme kurar. `initdb` çalıştırabilen, yönetici olmayan bir kullanıcı gerekir.

```sh
python -B scripts/postgres_test.py target/release/sql-witness --pg-bin "$(pg_config --bindir)" --wide 2000000
python -B scripts/postgres_test.py target/release/sql-witness --pg-bin "$(pg_config --bindir)" --journal-size 2000000
```
