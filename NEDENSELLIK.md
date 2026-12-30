# SQL Witness · Bir veya daha fazla hücredeki farkı açıklama

## Ortak açıklama · 0.14.0-dev.1

[İki hücreli örnek rapor](SQL-Witness-Joint.html#lineage). Satış raporunda indirim uygulanınca toplam 140'tan 110'a düşüyor. Yeni sorgu 13 numaralı satışı yalnızca tutar en az 30 ise işaretliyor. Tutar 25 olduğu için işaretli satış sayısı 1'den 0'a iniyor.

Toplamı eşitleyen dört çift var. İşaretli satış sayısını eşitlemek için 13 numaralı satışı çıkarmak yeterli. **İki hücreyi birlikte eşitleyen en küçük kümeler 11 ile 13 ve 12 ile 13.** İlk çiftte her iki sorgu 55 ve 0, ikincisinde 75 ve 0 döndürüyor.

Bu dalı `cargo build --locked` ile derle ve aşağıdaki satış örneğindeki gibi `sales.sqlite` dosyasını oluştur. Kaynak deposunun kökünde şu örneği kullan.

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
- `attribution=exact_shapley` için değerler açık olmalı, bütün tarama geçerli olmalı ve başlangıç dahil her iki sonuç her adımda işaretli 64 bit tamsayı olmalıdır. Diğer durumlarda paylar verilmez. Gerekçe `redacted`, `incomplete`, `invalid_subsets`, `non_integer_or_missing` veya `no_sources` olarak bildirilir.
