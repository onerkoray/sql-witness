# SQL Witness · Bir veya daha fazla hücredeki farkı açıklama

## 0.16.0 · Milyonluk tarama

[SQLite ve PostgreSQL ile geniş tarama](IZLEME.md) tek tablo ve tek tamsayı anahtarda 4.194.304 adaya kadar destek sunar. Aşağıdaki 262.144 sınırı 0.15.0 ve genel tarama yolu için geçerlidir.

## Paralel kaynak taraması ve etki grafiği · 0.15.0

`audit` ve `postgres` komutlarında `--explain --scan-workers 4` ile dört işçi kullanabilirsin. Varsayılan tek işçidir. Bir ile dört arasında seçim yap. Genel yolda `--candidate-pool` ile en çok 262.144 aday arasından seçim yapılabilir. Daraltma sonrasında en fazla 16 kayıt için açıklama aranır. Seçilenlerin dışındaki bir çözüm daha küçük olabilir.

- Aynı grubun iki yarısı eşzamanlı denenebilir. Sonraki grup, iki sonuç da alındıktan sonra seçilir. Alt küme deneyleri ve örneklemede gereken yeni sorgular küçük gruplara bölünür. Sonuçlar her zaman seri sırada birleştirilir. Bu nedenle en küçük kümelerin sırası ve aynı tohumla üretilen Shapley tahminleri korunur.
- SQLite her işçiye başlangıç anlık görüntüsünün özel bir kopyasını verir. Kopya başına 128 MiB sınırına ek olarak adaylar ve sorgu sonuçları bellek kullanır. İşçi sayısını makinenin kapasitesine göre seç. Tek sütunlu anahtarlarda grup eleme işlemi başına en çok 256 anahtar bağlanır. Bileşik anahtarlarda her kayıt kendi anahtar bileşenleriyle sınanır.
- PostgreSQL her işçi için ayrı TLS bağlantısı ve salt okunur REPEATABLE READ işlemi kullanır. İlk bağlantının `pg_export_snapshot()` ile oluşturduğu görüntü diğerlerine aktarılır. Aynı veritabanı sunucusuna ulaşmak ve görüntüyü paylaşabilmek gerekir. Paylaşım veya başlangıç doğrulaması başarısız olursa analiz hata verir. Bağlantı bütçen kısıtlıysa tek işçi kullan.
- [Pencere örneğinde](SQL-Witness-Graph.html#lin-map) 102 iki sorguyu, 104 yalnız yeni sorguyu etkiler. Grafikte bir kayda tıklayarak veya klavyeden seçerek iki tarafta oluşan değişimi incele. Kesikli çizgi, kaynak kaydının yalnızca başka kayıtlarla birlikte etkili olduğunun gözlendiğini belirtir. Çizgi bulunmaması, bu kaydın hiçbir koşulda etkili olmayacağını kanıtlamaz.
- [Ortak açıklamada](SQL-Witness-Graph-Joint.html#lin-map) **Çözüm kümesi** seçeneği tüm küme çıkarıldığında ne olduğunu gösterir. Tek bir kaydı seçtiğinde kartlar o kaydın tek başına etkisine döner. Birlikte açıklanan sütunlar arasında geçiş yapabilirsin. Rapor ağ bağlantısı gerektirmez. Gerçek kayıtlarda anahtarları ve değerleri gizli tutmak için `--show-keys` kullanma.

### Yerel ölçüm

[100.000 adaylı SQLite raporunda](SQL-Witness-Parallel.html#lin-map) 127 grup deneyiyle 10 kayıt seçildi. 175 alt küme ve 256 örnek sıralama ile 20000, 50001 ve 99997 numaralı kayıtlar bulundu. Üç kaydı birlikte çıkarmak farkı sıfırladı. Kaynak dosyanın SHA-256 özeti aynı kaldı. Bir ve dört işçiyle işçi sayısı alanı dışında tüm JSON sonuçları eşleşti.

| Aday | Kip başına koşu | Tek işçi | Dört işçi |
|---|---:|---:|---:|
| 100.000 | 3 | 12,03 sn | 5,46 sn |
| 262.144 | 1 | 28,49 sn | 15,52 sn |

Süreler programın başlatılması ve JSON çıktısının okunması dahil yerel sentetik testlerin medyanlarıdır. Üst sınır deneyi tek ölçümdür. PostgreSQL 16–19 için 8.192 adayda iki kipin veri kökeni çıktıları karşılaştırıldı. [Ham sonuçlar](parallel-validation.json) üretim ortamı kapasitesini göstermez.

Kaynak deposunda Python 3.10+, Rust, Node.js ve Chrome ile çalıştır. Windows GNU derlemesinde program yolu olarak `target/windows/release/sql-witness.exe` kullan.

~~~sh
cargo build --release --locked
python -B scripts/parallel_test.py target/release/sql-witness --size 100000 --repeats 3 --html large.html
python -B scripts/parallel_test.py target/release/sql-witness --size 262144
python -B scripts/graph_samples.py target/release/sql-witness
npm ci --ignore-scripts
node scripts/graph-test.mjs
~~~

## Binlerce kayıtta aday seçimi ve Shapley tahmini · 0.14.0

[Raporu indirip tarayıcıda aç](SQL-Witness-Screen.html#lineage) · [SQLite ve PostgreSQL sonuçları](screen-validation.json) · [Test kodu](scripts/screen_test.py)

8.192 satırlı örnekte yeni sorgu, en az bir işaretli kayıt kaldığı sürece toplama 30 ekler. Tek başına hiçbir kaydı çıkarmak bu farkı kapatmaz. İşaretli kayıtlar 1777, 5321 ve 8189'dur. Üçünü birlikte çıkarmak iki sonucu da 8.189 yapar.

Kaynak paketinin kökünde yeni bir veritabanı dosyası kullan. Windows paketinde derleme adımını atla ve programı `.\sql-witness.exe` yolundan çalıştır.

~~~powershell
cargo build --locked --release
python -c "import sqlite3,pathlib; db=sqlite3.connect('screen.sqlite'); db.executescript(pathlib.Path('examples/screen.sql').read_text()); db.close()"
.\target\release\sql-witness.exe audit --db screen.sqlite --before examples/screen-before.sql --after examples/screen-after.sql --key id --focus "[1]" --column total --lineage --explain --candidate-pool 8192 --screen-budget 95 --trace-rows 10 --depth 1 --worlds 1 --explain-budget 175 --shapley-samples 1024 --shapley-seed 2026 --shapley-bound 32 --show-keys --html screen.html
~~~

PostgreSQL için örnek tabloyu boş bir deneme veritabanında kur. [Bağlantı seçeneklerini](POSTGRESQL.md) kullanarak `postgres` komutuna aynı sorguları ve analiz seçeneklerini ver. `--db` ve `--worlds` SQLite'a özgüdür.

### Arama neyi kanıtlar?

1. Genel yolda `--candidate-pool` 1 ile 262.144 arasında bir üst sınırdır. En az `--trace-rows` kadar olmalıdır. Verilmediğinde doğrudan eski kayıt seçimi kullanılır. Havuz, keşfedilen anahtarlardan oluşturulur. Daha büyük tablolarda havuzun dışına düşen kayıtlar sınanmaz.
2. `--screen-budget` en çok kaç grup deneyi yapılacağını belirler. Varsayılan 127, aralık 3–4.095. Algoritma aday grubunu ikiye böler. Her yarının sorgular arasındaki farkı nasıl değiştirdiğine hem tek başına hem de kardeş grup çıkarılmışken bakar. Önce daha çok hedefi, ardından tamsayı farkını daha fazla etkileyen grupları inceler. Aynı anda birbirini dengeleyen etkiler, kısıt ihlalleri veya düşük bütçe yanıltıcı olabilir.
3. `lineage.screening` havuz büyüklüğünü, kullanılan grup deneylerini, geçersiz denemeleri ve seçilen kayıt sayısını verir. Kalan en fazla 16 kayıt için küçük kümelerden başlayan açıklama araması yapılır. Örnekte on adayın tüm tekli, ikili ve üçlü kümeleri 175 denemede taranır. **Minimum yalnız seçilen adaylar içinde geçerlidir.** Tarama bütün veri tabanı için en küçük çözümü garanti etmez.
4. `--shapley-samples` eksik taramada 30–100.000 rastgele sıralama kullanır. `--shapley-seed` varsayılanı 42'dir. Aynı sürüm, aday sırası, veri ve başlangıç değeriyle tekrarlanabilir. Tüm kümeler zaten geçerli ve eksiksiz tarandıysa kesin hesap önceliklidir.

### Tahmin ve güven aralığı

Her sıralamada seçili kayıtlar tek tek dışlanır. Her adımda çıkarılmadan önceki değerden sonraki değer çıkarılır. İki sorgunun katkıları aynı sırada ölçülür. Fark payı için her adımda yeni sorgu katkısından eski sorgu katkısı çıkarılır. Böylece birlikte değişen iki değerin belirsizliği doğrudan fark üzerinden ölçülür. Seçilmeyen tüm girdiler sabit kalır.

Örnekleme, açıklamanın sıralı arama bütçesine ek bir maliyettir. Hesaplanmış alt kümelerin sonuçları tekrar kullanılır. `sampling.additional_masks` eklenen benzersiz deneyleri sayar. Örnekleme minimum çözüm sayısını, sorumluluğu veya taramanın tamamlanma durumunu değiştirmez. Görülmeyen kümelerdeki geçersiz sonuçları dışlayamaz. Gözlenen geçersiz bir küme veya eksik ya da tamsayı olmayan hedef için tahmin yayımlanmaz. `--show-keys` kapalıysa tutarlar gizlenir ve örnekleme yapılmaz.

JSON içinde `attribution=sampled_shapley` ve her kayıt için `estimate.shapley` ile `estimate.gap_share` bulunur. Bunlar ortalama (`mean`), standart hata (`standard_error`) ve %95 aralık (`interval`) içerir.

- Varsayılan normal yaklaşım ortalamaya standart hatanın yaklaşık 1,96 katını ekler ve çıkarır. Gözlenen varyans sıfırsa aralık null döner. Nadir etkileşimlerde veya az örnekte bu aralık güvenilir olmayabilir.
- Önceden bilinen bir mutlak sınır B varsa `--shapley-bound B` kullan. B, iki sorgunun tek tek marjinal katkılarını ve bu katkıların farkını **tüm olası sıralamalarda** sınırlamalıdır. Örnekte en yüksek değişim 31 olduğu için 32 uygundur. Motor gözlenen bir aşımda işlemi durdurur. n sıralama için Hoeffding yarı genişliği B × √(2 ln(40) / n) olur. Aralık [−B, B] ile kesiştirilir.
- Her aralık tek bir kaydın tek bir katkısı içindir. Raporun tüm aralıklarının aynı anda doğru olma olasılığını veya aday seçiminde bir kaydın kaçırılma riskini ölçmez.

[Kalibrasyon deneyi](scripts/calibrate.py) dört satışın 24 ekleme sırasından bulunan gerçek değerleri 100 ayrı başlangıç değeri ve deney başına 512 sıralamayla karşılaştırır. Dört kayıt için normal aralıklar sırasıyla 95, 95, 96 ve 96 denemede gerçek değeri içerdi. [Bu ölçüm](shapley-validation.json) örnek veriye özgüdür.

### Yerel yük testini tekrarla

~~~powershell
python -B scripts/screen_test.py .\target\release\sql-witness.exe
python -B scripts/screen_test.py .\target\release\sql-witness.exe --wide
python -B scripts/calibrate.py .\target\release\sql-witness.exe
~~~

İki denemede de 8.192 satır ve 95 grup sorgusu kullanıldı. On kayıt seçildiğinde 175 sıralı ve 839 ek küme denendi. Bu küçük örnekte tam tarama da benzer maliyettedir. 16 kayıt seçildiğinde 65.535 olasılığın 696'sı sıralı aramada ve 8.868'i katkı tahmininde denendi. Bu sayılara grup sorguları ve ilk çözümün tekrar kontrolü dahil değildir. [Sonuç dosyası](screen-validation.json) her kurulum için tek yerel çalışmanın süresini içerir. Üretim gecikmesini veya kapasiteyi ölçmez.

## Ortak açıklama · 0.14.0

[İki hücreli örnek rapor](SQL-Witness-Joint.html#lineage). Satış raporunda indirim uygulanınca toplam 140'tan 110'a düşüyor. Yeni sorgu 13 numaralı satışı yalnızca tutar en az 30 ise işaretliyor. Tutar 25 olduğu için işaretli satış sayısı 1'den 0'a iniyor.

Toplamı eşitleyen dört çift var. İşaretli satış sayısını eşitlemek için 13 numaralı satışı çıkarmak yeterli. **İki hücreyi birlikte eşitleyen en küçük kümeler 11 ile 13 ve 12 ile 13.** İlk çiftte her iki sorgu 55 ve 0, ikincisinde 75 ve 0 döndürüyor.

Kaynak kodunu `cargo build --locked` ile derle ve aşağıdaki satış örneğindeki gibi `sales.sqlite` dosyasını oluştur. Kaynak deposunun kökünde şu örneği kullan.

~~~powershell
.\target\debug\sql-witness.exe audit --db sales.sqlite --key id --before examples/joint-before.sql --after examples/joint-after.sql --lineage --focus "[1]" --column total --also-column flagged --trace-rows 4 --depth 1 --worlds 1 --explain --show-keys --html joint.html
~~~

PostgreSQL komutunda da bu sorgu dosyalarını ve `--column total --also-column flagged` seçeneklerini kullanabilirsin. Ana sütunla birlikte en fazla sekiz farklı sütun seçilebilir. Sütunların iki sorguda da bulunması, anahtar dışında olması ve `--limit` değerinin tüm hedeflere yetmesi gerekir.

Her aday küme için aynı iki sorgu çıktısı üzerinde tüm hedefler sınanır. Başlangıçta farklı olan hücreler eşitlenmeli, eşit olanlar ayrışmalıdır. Arama bütçesi sütun sayısıyla çarpılmaz. Tekrar doğrulama tüm hedefleri kapsar.

JSON'da ana hedef `lineage.explanation`, ek hedefler `lineage.explanation.additional` dizisindedir. Sıra komut satırındakiyle aynıdır. `goal` sütuna özgüdür. Çözüm kümeleri, en küçük boyut ve sorumluluk puanları ortak hedefe aittir. Doğrudan değişimler ve Shapley katkıları her sütun için kendi biriminde hesaplanır. Raporda sonuç hücresini değiştirdiğinde aynı kayıt kümesi seçili kalır.

[SQLite raporu](SQL-Witness-Causes.html#lineage) · [PostgreSQL raporu](SQL-Witness-Causes-Postgres.html#lineage) · [Bağımsız hesaplama](scripts/causal_test.py) · [Test sonuçları](causal-validation.json)

Mobil ve masaüstü raporunu otomatik kontrol etmek için Chrome ve Node.js kurulu bir bilgisayarda `npm ci --ignore-scripts` ve ardından `node scripts/joint-test.mjs` çalıştır.

## İndirimi tetikleyen satışlar

11, 12, 13 ve 14 numaralı satışların tutarları 60, 40, 25 ve 15 birim. İlk sorgu 140 döndürür. İkincisi toplam 80 veya üzerindeyse 30 düşer ve 110 döndürür. Farkı yeni sonuç eksi ilk sonuç olarak ölçüyoruz.

Windows paketini açıp yeni bir SQLite dosyasıyla çalıştır.

~~~powershell
python -c "import sqlite3,pathlib; db=sqlite3.connect('sales.sqlite'); db.executescript(pathlib.Path('examples/causes.sql').read_text()); db.close()"
.\sql-witness.exe audit --db sales.sqlite --key id --before examples/causes-before.sql --after examples/causes-after.sql --lineage --focus "[1]" --column total --trace-rows 4 --depth 1 --worlds 1 --explain --show-keys --html causes.html
~~~

[PostgreSQL bağlantısını](POSTGRESQL.md) hazırladıktan sonra örneği ayrı bir deneme veritabanında çalıştırabilirsin. Yönetici örnek tabloyu `examples/causes.sql` ile kurmalı ve okuma rolüne SELECT yetkisi vermeli. Aşağıdaki bağlantı değerlerini kendi ortamına göre değiştir.

~~~powershell
.\sql-witness.exe postgres --host db.example.org --database reporting --user report_reader --key id --before examples/causes-before.sql --after examples/causes-after.sql --lineage --focus "[1]" --column total --trace-rows 4 --depth 1 --explain --show-keys --json
~~~

Her satış tek başına çıkarıldığında indirim sürer. En büyük satış çıkarıldığında bile toplam tam 80 olur. İki satış birlikte çıkarıldığında dört farklı çift farkı kapatır.

| Çıkarılan satışlar | İlk sorgu | Yeni sorgu | Kalan fark |
|---|---:|---:|---:|
| 11 ve 12 | 40 | 40 | 0 |
| 11 ve 13 | 55 | 55 | 0 |
| 12 ve 13 | 75 | 75 | 0 |
| 11 ve 14 | 65 | 65 | 0 |

## Üç ölçüyü nasıl okumalı?

| Satış | Tek başına çıkarıldığında ilk / yeni sonuç değişimi | Sorumluluk | İlk sonuca katkı | Yeni sonuca katkı | Farktaki pay |
|---|---:|---:|---:|---:|---:|
| 11 | −60 / −60 | 1/2 | 60 | 47,5 | −12,5 |
| 12 | −40 / −40 | 1/2 | 40 | 32,5 | −7,5 |
| 13 | −25 / −25 | 1/2 | 25 | 17,5 | −7,5 |
| 14 | −15 / −15 | 1/2 | 15 | 12,5 | −2,5 |

- **Doğrudan etki** (`direct.delta`) kaydı tek başına çıkarınca her sorgudaki değişimi gösterir. Yeni deney sonucu eksi başlangıç sonucu olarak hesaplanır. Geçersiz deneyde `direct` boştur.
- **Sorumluluk** (`responsibility`) kaydın belirleyici olduğu en küçük geçerli deneydeki kayıt sayısının tersidir. `contingency` kümesini tek başına çıkarmak hedefe ulaşmaz. İncelenen kaydı da çıkarınca hedefe ulaşılır. Bu iki deney de geçerli olmalıdır. Puan bir olasılık değildir. Belirleyici örnek bulunmadığında tam taramada 0, kısmi taramada null döner.
- **Katkı** (`shapley`) seçili kayıtların tüm eklenme sıralarında kaydın sağladığı ortalama değişimdir. Diğer girdiler sabit kalır. Motor aynı alt kümeyi tekrar tekrar çalıştırmadan bu ortalamayı hesaplar. n kayıt arasında bir satıştan önce tam olarak belirli k kaydın geldiği sıra sayısı k! × (n−k−1)! olur. Sonuçlar sadeleştirilmiş kesirler olarak saklanır.

`gap_share` yeni sorguya katkıdan ilk sorguya katkıyı çıkarır. Paylar toplamı `baseline_gap − residual_gap` değeridir. Tüm seçili kayıtlar çıkarıldıktan sonra kalan sabit fark kayıtlara dağıtılmaz. Örnekte kalan fark 0 olduğu için paylar −30 eder.

## Arama kapsamı ve sınırlar

`--explain` için `--lineage`, `--focus`, `--column`, pozitif bir izleme bütçesi ve pozitif rapor limiti gerekir. `--focus-only` karşılaştırmayı da seçilen anahtarla sınırlar. Ayrı bir deney olarak tekil tutar değişikliklerini takip etmek için [kayıt etkisi](VERI-KOKENI.md) seçeneklerini (`--all-effects`, `--vary`) kullan.

1. Hedef hücre farklıysa (`equalize`) iki sorgunun da aynı, mevcut ve NULL olmayan değeri döndürmesi gerekir. İki satırın birlikte kaybolması farkı açıklamaz. Başlangıçta hücreler eşitse (`separate`) birinin kaybolması dahil herhangi bir ayrışma aranır.
2. Arama yalnızca raporun seçtiği en fazla 16 kaydı kapsar. En küçük küme, bu adaylar içinde geçerli bir deneyle hedefi sağlayan en az sayıda kayıttır. Seçilmeyen bir kayıt daha küçük bir açıklama sağlayabilir. Bir iş kuralının doğruluğu veya gerçek hayattaki neden hakkında hüküm verilemez.
3. SQLite özel kopyada kayıt siler ve geçersiz deneyleri sayar. PostgreSQL aynı salt okunur anlık görüntüde kayıtları sorgu girdisinden dışlar. Yabancı anahtarlar ve silme davranışı iki motorda farklı sonuçlar doğurabilir.
4. Teklilerden başlanır, aynı boyuttaki kümeler sabit maske sırasıyla denenir. İlk çözüm iki sorguyla yeniden çalıştırılır. Odak sonuçları değişirse rapor durdurulur. `--depth` normal etki deneyleri için 1–3 arasındadır. Açıklama taraması bu derinliği aşabilir.
5. `--explain-budget` varsayılan 255, üst sınır 65.535, alt sınır en az seçili kayıt sayısıdır. n seçili kayıt için 2ⁿ−1 deney tam taramadır. Normal izleme ile ortak deneyler paylaşılır. Normal izleme, diğer denetimler ve ilk çözümün tekrarı ayrıca sorgu çalıştırabilir. Maliyet üstel büyür.

## JSON ve gizlilik

`--json` ile `lineage.explanation` nesnesini incele. `solutions[].sources`, `records[].source` ve `contingency`, `lineage.sources` dizisinin sıfırdan başlayan indislerini kullanır.

- `status` değeri `minimum_found`, `no_solution`, `budget_exhausted` veya `no_sources` olur. Bütçe bitince sonuç bulunamaması, kalan kümelerde çözüm olmadığı anlamına gelmez.
- `examined` denenmiş, `rejected` geçersiz, `space` tüm olası boş olmayan kümelerin sayısıdır. `exhaustive` tümünün denendiğini gösterir. `replayed` ilk çözümün tekrarlandığını belirtir.
- `minimum_size` en küçük boyuttur. `minimum_count` bu boyutta bulunan çözüm sayısıdır. `ties_complete` o boyuttaki tüm seçeneklerin tarandığını gösterir. `ties_truncated` açıksa yalnızca ilk 100 örnek listelenir.
- `--show-keys` anahtarları ve değerleri açar. Hassas veride raporu paylaşmadan önce bu seçeneği kaldır. `--counts-only` özet verir. Varsayılan raporda sayılar, sorumluluk ve kayıtlar arası ilişkiler yine görülebilir.
- `attribution=exact_shapley` için değerler açık olmalı, bütün tarama geçerli olmalı ve başlangıç dahil her iki sonuç her adımda işaretli 64 bit tamsayı olmalıdır. Eksik taramada isteğe bağlı örnekleme kullanılabilir. Pay verilemediyse gerekçe `redacted`, `incomplete`, `invalid_subsets`, `non_integer_or_missing` veya `no_sources` olarak bildirilir.
