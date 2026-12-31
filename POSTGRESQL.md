# SQL Witness · PostgreSQL

[0.17.0 sürekli izleme, alarmlar ve metrikler](CANLI-IZLEME.md)

[0.16.0](IZLEME.md#postgresql) iki milyon adayla doğrulanmış kaynak taraması ve `pg-track` ile [WAL](IZLEME.md#wal) veya tetikleyici günlüğünden takip ekler. Aşağıdaki komutlar 0.15.0 sürümünde de kullanılabilir.

[Satış örneği](SQL-Witness-Causes-Postgres.html#lineage) dört kaynak kaydının 15 alt kümesini aynı anlık görüntüde sınar. [Açıklama kılavuzu](NEDENSELLIK.md) en küçük küme ve katkı payları için gereken seçenekleri gösterir. PostgreSQL deneyi satırları sorgu girdisinden dışlar. Yabancı anahtarların gerçek bir DELETE işleminde doğuracağı sonuçları modellemez.

`postgres` komutu iki UTF-8 sorgu dosyasını aynı bağlantı ve aynı salt okunur REPEATABLE READ işlemi içinde çalıştırır. Sonuçlar bellekte karşılaştırılır. Her iki sorgu da tamamlanıp işlem geri alınmadan rapor yazılmaz. JSONL ara dosyası ve yerel psql kurulumu gerekmez.

## İlk deneme

Paket dizininde PowerShell aç. Aşağıdaki örnekte sunucuyu, rolü ve veritabanı adını kendi ortamına göre değiştir. İki örnek dosyası sabit satırlar kullanır, sunucuda tablo oluşturmana gerek yok.

~~~powershell
$login = Get-Credential -UserName 'report_reader' -Message 'PostgreSQL okuyucu rolü'
$env:SQL_WITNESS_PGPASSWORD = $login.GetNetworkCredential().Password
try {
    .\sql-witness.exe postgres --host db.example.org --port 5432 --database reporting --user $login.UserName --before examples/pg-before.sql --after examples/pg-after.sql --json --show-keys
} finally {
    Remove-Item Env:SQL_WITNESS_PGPASSWORD -ErrorAction SilentlyContinue
}
~~~

Beklenen çıktı `contribution_changed=1`. 101 numaralı sipariş iki kere sayılıyor, 102 ise kayboluyor. Adet, toplam, en küçük ve en büyük tutarlar aynı kalıyor. [İlk sorgu](examples/pg-before.sql) · [Yeni sorgu](examples/pg-after.sql)

### Bağlantı ve izinler

- TLS zorunludur. Sunucu adının sertifikayla eşleşmesi gerekir. Varsayılan WebPKI kökleri yerine özel bir sertifika otoritesi kullanıyorsan `--ca kurum-koku.pem` ekle. Bu dosya PEM biçiminde güvenilen kök sertifika içermeli.
- Parola komut satırına yazılmaz. Otomasyonda `SQL_WITNESS_PGPASSWORD` değişkenini yalnız ilgili işleme aktar. Masaüstü örneğini ayrı bir PowerShell oturumunda çalıştır. İşlem ortamı, alt süreçler ve günlükler için erişimi sınırla.
- Yalnızca gerekli tablolar üzerinde SELECT yetkisi olan bir rol ve güvendiğin SQL dosyalarını kullan. Her dosyada tek, parametresiz, deterministik sorgu olmalı. Salt okunur işlem tüm dış etkileri engelleyen bir yalıtım sağlamaz. Özellikle yan etkili işlevlerden kaçın. [İşlem ayarları](https://www.postgresql.org/docs/current/sql-set-transaction.html) ve [izolasyon düzeyleri](https://www.postgresql.org/docs/current/transaction-iso.html) PostgreSQL belgelerinde açıklanır.
- Bağlantı zaman aşımı adres başına 8 saniyedir. `--timeout-ms` sunucunun ifade başına uyguladığı süredir. Varsayılan 30.000, aralık 1–300.000 ms. İşlem içinde boşta bekleme sınırı 60 saniyedir. Bunlar tüm program için bir süre garantisi sağlamaz.
- Veri tabanındaki kimlikler ve hücreler hassas olabilir. CI için `--counts-only --strict --fail-on any` önerilir. Ayrıntılı rapor ancak bilinçli olarak `--show-keys` ile alınmalı.

## İki inceleme biçimi

**Katkılar** · `--key` verilmediğinde iki sorgu sırasıyla `group_key, row_id, value` alanlarını döndürmeli. Anahtarlar metin veya tamsayı, katkı tamsayı olmalı. NULL kabul edilmez. Aynı satırın tekrarları korunur. Tutarları kuruş gibi tam birimlere iş kurallarına göre dönüştür. Sayım için katkı olarak 1 kullanabilirsin.

**Anahtarla karşılaştırma** · Örneğin `--key region,id` ile her iki sonuçta bu alanlar birlikte benzersiz olmalı. Sütun adları kullanılır. Satır ve sütun sırası önemli değildir. Rapor eklenen ve silinen kayıtları, ortak alanlardaki hücre değişikliklerini ve eklenen ya da kaldırılan sütun adlarını gösterir. JSON varsayılandır.

~~~powershell
.\sql-witness.exe postgres --host db.example.org --database reporting --user report_reader --key region,id --before old.sql --after new.sql --strict --fail-on any --html review.html
~~~

Anahtarlar için smallint, integer, bigint, text, varchar ve char desteklenir. Anahtar dışındaki alanlarda ayrıca boolean, sonlu real, double precision ve NULL kullanılabilir. Tür adlarındaki değişiklikler ayrı bir şema denetimi olarak raporlanmaz. Tarih, UUID ve numeric gibi diğer türleri kararlı bir temsile açıkça dönüştür. Büyük JSON tamsayılarını okuyan uygulamaların sayı hassasiyetini kontrol et.

`--max-rows` her sorgu için varsayılan olarak 1.000.000 sınırı koyar. Program sonuçları bellekte tutar. Sınırı aşan, belirsiz anahtarlı veya başarısız sorgularda kısmi karşılaştırma üretilmez. İşlem hatalarında çıkış kodu 2 olur. Değerlendirme tamamlandıktan sonra `--strict` iki boş sonuç için 2, `--fail-on any` fark için 1 döndürür. `--fail-on summary` yalnız katkı kipinde kullanılabilir. Varsayılan davranış başarılı değerlendirmede 0 döndürmektir.

PostgreSQL komutu kaynak üzerinde silme ve değişiklik denemesi yapmaz. Sonlu örnek araması, sıralı karşılaştırma ve yürütme planları SQLite tarafındadır. Bağlantısız ortamlarda [JSONL aktarımı](examples/postgres.sql) ve `replay` çalışmaya devam eder.

## Salt okunur kayıt etkisi

[Örnek raporda](SQL-Witness-Postgres.html#lineage) 100001 numaralı ödemeyi seç. İlk sorgu 600’e iner, ikinci sorgu 1.000 kalır. [Örnek veriyi](examples/focus.sql) yalnız boş bir test şemasında oluştur. İstemciye ilgili tabloları okuyabilen bir rol ver.

~~~powershell
.\sql-witness.exe postgres --host db.example.org --database reporting --user report_reader --before examples/focus-before.sql --after examples/focus-after.sql --key region,customer --focus '["TR",7]' --lineage --column total --trace-rows 3 --depth 2 --focus-only --html etki.html
~~~

`--trace-rows` varsayılan olarak 0’dır. 1–16 arasında bir değer, `--focus` ve pozitif `--limit` ile deneyler açılır. `--depth` varsayılan 1, üst sınır 3’tür. 16 kayıtta 696 küme için iki sorgu ayrı ayrı çalışabilir. `--timeout-ms` tek ifade içindir. Tüm işlemin süresini sınırlamaz.

1. İki sorgunun kaynak tablolarını ve birincil anahtarlarını aynı işlemde bulur. Filtrelere ve sonuç anahtarına uyan adayları toplar.
2. Sorgudaki tablo başvurularına anahtarla dışlama koşulları ekler. Kimlikler parametre olarak bağlanır. Tekrarlanan tablo başvuruları aynı kaydı birlikte dışlar.
3. Hiçbir kaydı dışlamadan seçili satırın özgün sonuçla eşleştiğini denetler. Küçük kümelerden başlayarak deneyleri yürütür. Başlangıç kontrolünü yineler ve işlemi geri alır. Doğrulama hatası, süre aşımı veya sorgu hatasında kısmi sonuç yayımlamaz.

`method=exclusion` yalnızca sorgu girdilerinden dışlama anlamına gelir. Veri yazılmaz, geçici tablo oluşturulmaz, yabancı anahtar ve silme tetikleyicileri çalışmaz. Aynı yetkilerle görülebilen kayıtlar test edilir. Kararlı ve güvenilen sorgular kullan. Saat veya rastgele değer gibi değişken girdiler güvenilir etki ölçümünü engeller.

### Kayıt değerini salt okunur sorguda değiştirme

[Örnek şemayı](examples/effects.sql) boş bir test veritabanında oluşturup okuma rolüne SELECT yetkisi ver. Mevcut bağlantı ayarlarına aşağıdaki seçenekleri ekle.

~~~powershell
--key id --before examples/effects-before.sql --after examples/effects-after.sql --lineage --source 'entries=[1]' --all-effects --vary entries.amount=125 --show-keys --html impact.html
~~~

Motor birincil anahtarı eşleşen satırda `CASE` ifadesiyle alternatif değer döndürür. Aynı tabloya yapılan tüm başvuruları aynı işlem içinde değiştirir. Önce özgün değerle iki tam sonucu yeniden doğrular. Gerçek kayıtlar değişmez. Veri yazma kuralları, tetikleyiciler, kısıtlar ve zincirleme işlemler benzetilmez. `method=exclusion` temel dışlama yöntemidir. Değer deneyleri ayrıca `record_effects[].action=update` olarak kaydedilir.

Kaynak alanı anahtara dahil olmayan, başlangıç değeri NULL olmayan smallint, integer veya bigint olmalıdır. Üretilen sütunlu tablolar bu değer deneyinde desteklenmez. [Hücre değişimleri](SQL-Witness-Effects-Postgres.html#lineage) · [Küme işlemleri](SQL-Witness-Sets-Postgres.html#lineage)

[Gruplu pencere analizinde](VERI-KOKENI.md) bölüm anahtarını `--key` listesine katmak, uygun sorgularda gereksiz grupların okunmasını önleyebilir. PostgreSQL 16–19 üzerinde bölüm araması, NULL bölüm üyeleri ve bileşik anahtarlar, aynı sorgunun tüm bölümleri işleyen biçimiyle karşılaştırıldı. [İki milyon satırdaki indeks ve eşzamanlılık ölçümleri](PERFORMANS.md) yerel PostgreSQL 19.0 sunucusuna aittir.

[Ağaç örneğinde](SQL-Witness-Tree-Postgres.html#lineage) motor önce özyinelemeli CTE’yi izler. Aynı SELECT, kayıtları seviyeye göre gruplayıp `HAVING` sonrasında iki seviyelik bir pencere hesaplar. Salt okunur sorgularda beş adayın tekli ve ikili dışlamalarıyla 15 deney yapılır. [Yerel yük testi](PERFORMANS.md) PostgreSQL 19.0 sürelerini içerir.

[Çok aşamalı örnek](SQL-Witness-Stages-Postgres.html#lineage) siparişleri ve iadeleri UNION ALL ile toplar. Dört SELECT üzerinden seçilen hücreye geri bağlanan kayıtları izler. Normal tablolar ve tamsayı, text veya varchar birincil anahtarlar gerekir. Bileşik anahtarlar ve JOIN desteklenir. Kaynak alanlarına okuma yetkisi gerekir. Doğrusal özyinelemeli CTE’ler, diğer desteklenen CTE’ler, adlandırılmış alt sorgular, UNION, UNION ALL, INTERSECT, EXCEPT ve desteklenen pencereler için [aday seçimi sınırları](VERI-KOKENI.md) geçerlidir. Görünümler, kalıtımlı üst tablolar ve anahtarsız tablolar desteklenmez. Şema nitelemeli tablolara kısa takma ad ver. Karmaşık sorguları incelemek için `--trace-rows` seçeneğini kaldırarak metaveri ve ifade yollarını görebilirsin.

Boş bir test şemasında önce [window.sql](examples/window.sql), ardından [stages-extra.sql](examples/stages-extra.sql) çalıştırıldığında aşağıdaki komut 102 numaralı işlem için adayları bulur.

~~~powershell
.\sql-witness.exe postgres --host db.example.org --database reporting --user report_reader --before examples/window-before.sql --after examples/window-after.sql --key seq --lineage --column balance --focus '[102]' --focus-only --trace-rows 4 --depth 2 --show-keys --html pencere.html
~~~

## Sütun kökeni

PostgreSQL 16–19 sınamasında iki tablodan gelen tutarlar `UNION ALL` ile birleştirilir. `SUM OVER` için sıralama yönü değiştiğinde seçilen satırın bakiyesi 1.000 kalır. JSON raporunda `changed_paths` alanı `balance` sütununu içerir. Bu pencere örneğinde kayıt deneyi kapalı olduğundan bu fark tek başına `--fail-on lineage` sonucunu değiştirmez.

`--key id --lineage` ile sonuç sütunlarının PostgreSQL tarafından bildirilen şema, tablo ve alanlarını inceleyebilirsin. Takma adlar desteklenir. Hesaplanmış alanlarda SQL metninden çözümlenebilen yollar, sunucunun bildirdiği doğrudan kökenden ayrı gösterilir. Kaynak değişimlerini sınamak için `--fail-on lineage` kullan. [Veri kökeni kılavuzu](VERI-KOKENI.md) gözlem sınırlarını açıklar.

## Tekrarlanabilir bağlantı testi

[Sonuçlar](postgres-validation.json) Windows x64 istemcisiyle PostgreSQL 16.16, 17.12, 18.7 ve 19.0 üzerinde alındı. İlk üç sunucu Docker, sonuncusu geçici yerel kümedir. Bunlar farklı sunucu sürümleridir. İstemci işletim sistemlerinin doğrulaması ayrı yapılır.

Kaynak paketindeki test Python 3.10+, OpenSSL ve PostgreSQL araçlarını kullanır. OpenSSL PATH üzerinde değilse `--openssl` ile tam yol ver. Doğrudan küme testinde initdb çalıştırabilen normal bir işletim sistemi hesabı kullan.

~~~powershell
python -B scripts/postgres_test.py target/windows/release/sql-witness.exe --pg-bin "C:\Program Files\PostgreSQL\19\bin"
~~~

İsteğe bağlı `--docker 16` ile ilgili `postgres:16-bookworm` imajını kullanabilirsin. Bu kipte yerel psql ve Docker gerekir. Test kendi sertifikalarını, tek kullanımlık hesaplarını ve yerel portunu üretir. Kendi oluşturduğu küme veya kapsayıcıyı çıkışta kapatır. Mevcut veritabanı bağlantı ayarlarını kullanmaz.

Test eşzamanlı güncellemeyi, geçersiz güven kökünü, rol kısıtlarını, yazma girişimini, zaman aşımını, kopan oturumu ve kısmi sonuç reddini kapsar. Aynı veri için doğrudan bağlantı, JSONL ve SQLite raporları birebir karşılaştırılır.
