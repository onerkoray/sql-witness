# SQL Witness · Veri kökeni

**Bir farkı kapatmak için en az kaç kayıt çıkarmalıyım?** [Nedensel veri kökeni kılavuzu](NEDENSELLIK.md) tek bir hücre için `--explain` kullanımını, sorumluluk puanını ve farkın kayıtlara dağıtımını açıklar. `--depth` normal etki deneylerinin derinliğini, `--explain-budget` açıklama için taranan alt küme sayısını belirler.

**İki sorgu da 1.250 gösterirken hangi kayıtlar değişmiş olabilir?** [Çevrimdışı raporu](SQL-Witness-Audit.html#lineage) aç. Sonuç hücresi olarak **total**, kaynak olarak **orders · [102]** seç. 102 çıkarıldığında ilk sorgunun toplamı 750’ye iner. Yeni sorgu bu siparişi zaten saymadığı için toplamı değişmez.

~~~
.\sql-witness.exe audit --demo --lineage --depth 3 --show-keys --html inceleme.html
~~~

Kaynak filtresini sıfırla. İlk sorguda 101’in etkisini görebilmek için iki etiketini de birlikte çıkarmak gerekir. Tek başına silindiğinde iki yabancı anahtar boşa düşer. Yeni sorguda ise 101’e bağlı etiketlerden yalnızca birini çıkarmak toplamı değiştirmeye yeter. Her dal, başlangıç verisinin ayrı bir kopya işlemiyle sınanan bir kayıt kümesini gösterir.

## Kanıtın nasıl okunacağı

| Rapordaki bilgi | Dayanak ve yorum |
|---|---|
| Doğrudan sütun kökeni | SQLite sütun metaverisi veya PostgreSQL’in sonuç alanı için bildirdiği tablo ve sütun kimlikleri. PostgreSQL adları aynı işlemde sistem kataloglarından alınır. Tablo, görünüm veya sorgu yapısına göre bildirilen kaynak değişebilir. |
| Kaynak çözümlenemedi | Motor alanı bir kaynak sütununa bağlamadı. Özellikle SUM veya hesaplanmış bir ifadede bunun anlamı kaynağın bilinmemesidir. |
| Okunan alanlar ve işlevler | SQLite’ın sorguyu hazırlarken bildirdiği sorgu geneli bağımlılıklardır. JOIN ve WHERE alanlarını da içerebilir. Her alanın tek başına seçilen hücreyi ürettiği sonucu çıkarılamaz. |
| Kayıt etkisi | SQLite’ın bellek kopyasında, seçilen kayıtlar çıkarıldığında hücre değeri veya hücrenin varlığı değişti. Yalnızca geçerli düzenler grafiğe alınır. |
| PostgreSQL dışlama etkisi | Aynı salt okunur anlık görüntüde kaynak kaydı sorgu girdisinden dışlandığında seçilen hücrenin değeri veya varlığı değişti. Fiziksel silmenin kısıtlara uygunluğu sınanmaz. |
| Etki görülmedi | Örnek, derinlik veya kısıtlar nedeniyle bazı etkiler gözlenememiş olabilir. Kaynak bağımsızlığı kanıtı sağlamaz. |

Bir kaynak kümesi, aynı hücreyi etkileyen daha küçük **geçerli bir alt kümesi yoksa** grafiğe girer. Kayıtlar artan küme büyüklüğüyle incelenir. Aynı sorguda hem tekli hem ikili veya üçlü dallar bulunabilir. Değerlerin farkları toplanmamalıdır. Kayıtları çıkarmak özellikle JOIN, DISTINCT, MAX ve filtrelerde birbirinden bağımsız sonuçlar vermeyebilir.

## Hesaplama yolunu izle

Bir hücre seçtiğinde **SQL ifadesi** bölümü hesaplamada kullanılan alanları ve işlemleri gösterir. **Sorgudaki koşullar** bölümü satırları etkileyebilen JOIN, WHERE, GROUP BY ve HAVING ifadelerini ayrı listeler. Bunlar sorgu metninden elde edilen mantıksal yollardır. Çalışan planın operatör geçmişi veya belirli bir kaydın gerçekten hangi dala girdiğine ilişkin kanıt sayılmaz.

[İnteraktif örneği aç](SQL-Witness-Lineage.html#lineage)

[İlk](examples/lineage-before.sql) ve [yeni](examples/lineage-after.sql) örnek sorgularda `net` ara sorgusu sipariş tutarını ikiyle çarpar ve `fee` adıyla iletir. Sonuç bölgelere göre toplanır. İkinci sorgu ayrıca etiket tablosuna bağlanır.

~~~powershell
.\sql-witness.exe audit --db shop.sqlite --before examples/lineage-before.sql --after examples/lineage-after.sql --key region --lineage --column total --depth 3 --show-keys --html yol.html
~~~

`examples/orders.sql` verisiyle iki sorgunun sonucu 2.500 olur. Grafikte hesaplama yolu `orders.amount → * → net.fee → SUM → total` şeklinde görünür. Yıldız burada çarpma işlemidir. COUNT(*) için kaynak satır kümesi “Satırlar” olarak gösterilir. İkinci sorguda `labels.order_id` bir JOIN koşuludur. Tutarın doğrudan girdisi olarak gösterilmez.

JSON içindeki `lineage.queries[].formula` bölümünde `outputs` alanı her sonuç sütunu için kaynak ve adımları, `controls` koşul yollarını taşır. `partial=true` bazı ifadelerin atlandığını, `formula=null` ise sorgunun çözümlenemediğini belirtir. Sabitler yol metnine yazılmaz. Bu yüzden iki sabit değer arasındaki değişim yalnızca bu yollardan anlaşılamaz. Kaynak değişimi denetimi, sözdizimsel yolları bağımsız kanıt olarak kullanmaz.

## Aynı bakiye, farklı siparişler

[Pencere raporunu aç](SQL-Witness-Window.html#lineage) ve kaynak filtresinde **refunds · [104]** kaydını seç. [İlk sorgu](examples/window-before.sql) işlem numarasına göre artan, [ikinci sorgu](examples/window-after.sql) azalan sırada ilerler. İkisi de bölge içindeki ilk satırdan seçilen satıra kadar olan tutarları toplar. 105 numaralı sipariş başka bölgededir.

| 102 numaralı işlem | İlk sorgu · ASC | Yeni sorgu · DESC |
|---|---:|---:|
| Bakiyeye giren işlemler | 101, 102 | 104, 103, 102 |
| Tutarlar | 500 + 500 | −250 + 750 + 500 |
| Başlangıç bakiyesi | 1.000 | 1.000 |
| 104 çıkarılınca | 1.000 | 1.250 |
| 101 çıkarılınca | 500 | 1.000 |
| 102 çıkarılınca | Hücre yok | Hücre yok |

Yeni bir SQLite dosyasında [örnek şemayı](examples/window.sql) çalıştır. SQLite komut satırı aracıyla PowerShell üzerinden raporu oluşturabilirsin.

~~~powershell
sqlite3 events.sqlite ".read examples/window.sql"
sqlite3 events.sqlite ".read examples/stages-extra.sql"
.\sql-witness.exe audit --db events.sqlite --key seq --before examples/window-before.sql --after examples/window-after.sql --lineage --column balance --focus '[102]' --focus-only --trace-rows 4 --depth 2 --show-keys --html bakiye.html
~~~

- `UNION` ve `UNION ALL` dalları sütun sırasına göre eşleşir. Her birleşimde [1] sol, [2] sağ dalı gösterir. SQLite birleşik bir alan için yalnızca tek daldan metaveri döndürdüğünde bu alanın doğrudan kaynağı boş bırakılır.
- `SUM` işlevinin değer girdileri sipariş tutarı ve işareti çevrilen iade tutarıdır. `role: "partition"` bölgeyi, `role: "order"` sıralama anahtarını gösterir. Çerçeve sınırındaki sayısal sabitler `?` olarak gösterilir. Birden fazla sıralama anahtarında köşeli parantez önceliği belirtir.
- `changed_paths` iki tarafta da çözülen ve gösterilen yolları farklı olan sütunları listeler. Takma ad değişimleri de yolu değiştirebilir. Sabit değişimleri veya aynı girdilerin farklı kullanımları gözden kaçabilir. Bu liste CI kararını etkilemez. `changed_effects` SQLite kopyasındaki silme veya PostgreSQL sorgusundaki dışlama deneylerinde gözlenen etkileri karşılaştırır.

## Çok aşamalı aday seçimi

[SQLite raporunda](SQL-Witness-Window.html#lineage) veya [PostgreSQL raporunda](SQL-Witness-Stages-Postgres.html#lineage) **Aday kayıtlar** altındaki bir düğmeyi seç. İki sorgunun etki listeleri aynı kayda göre süzülür. Aynı düğmeyi yeniden seçince filtre kalkar.

1. Motor, odak anahtarını sonuçta bulur. Adlandırılmış ara sorguların çıktılarını ve CTE başvurularını takip eder. Tekrarlanan başvurulardan gelen kimlikleri birleştirir.
2. UNION dallarında çıktılar sütun sırasına göre eşlenir. Satırlar karşılaştırılırken iki NULL aynı kabul edilir. Farklı kaynaklar aynı sonucu ürettiyse ikisi de aday olabilir. Böylece UNION tarafından tekilleştirilen satırların ortak etkisi denenebilir.
3. Pencere için aynı bölümde seçilen satırın çerçevesine giren konumlar bulunur. Örneğin iki önceki satırdan başlayan bir toplamda, her kaynak satırı kendisinin ve sonraki iki satırın hedef olup olmadığını kontrol eder. Odak satırı silinirse hücre kaybolabileceği için kendisi de adaydır.
4. Kaynak anahtarları iki sorgu için ayrı belirlenir. Seçilen adaylar aynı sırayla her iki sorguda sınanır. 10.005 kayıtlık örnekte artan sıralama 101 ve 102’yi, azalan sıralama 102, 103 ve 104’ü seçer. Diğer bölgeye eklenen 10.000 işlem hedef pencereye girmez.

JSON içindeki `lineage.discovery[0]` ve `[1]` ilk ve yeni sorguya aittir. `selects`, `unions` ve `windows` çözümlenen yapıların sayılarını verir. `matched` sınırlı aday sorgularının bulduğu benzersiz kimlik sayısıdır. Tüm tablonun sayısı olarak kullanılamaz. `sources` deney için seçilen adayların `lineage.sources` dizisindeki indeksleridir. Bir adayın tek başına etkisi olmayabilir. Deney sonuçları `cells[].effects` içindedir.

### Aday bulma sınırları

- Doğrusal özyinelemeli CTE, özyinelemesiz CTE, adlandırılmış FROM alt sorgusu, açık sütunlar, GROUP BY, HAVING, UNION, UNION ALL, INTERSECT ve EXCEPT desteklenir. Hesaplanan ara alanlara ad ver. Aynı SELECT içinde pencere, HAVING koşulunu geçen gruplara uygulanır. Çok aşamalı kipte LIMIT, OFFSET ve SELECT * çözümlenmez. İlişkili alt sorguların ayrı sınırları aşağıda açıklanır.
- Pencere çağrısını doğrudan seç veya CAST ile dönüştür. Adlandırılmış ve satır içi pencereler, sabit çerçeve sınırları, sıralama, LAG ve LEAD için komşu satırlar değerlendirilir. ROWS ve konum işlevlerinde bağlayıcı bir sıralama anahtarı kullan. Eşit sıralama değerlerinde satır sırası değişebilir. Aynı ara çıktıyı üreten satırlar ek adaylar getirebilir.
- Sorgu başına en fazla 24 SELECT, 32 aşama ve 16 fiziksel tablo başvurusu işlenir. `__sw_` öneki yardımcı alanlara ayrılmıştır. `--trace-rows` deney sayısını sınırlar. Ara tabloların tamamı yine de okunabilir.
- [Bağımsız sınama](stages-validation.json) altı çerçeveyi artan ve azalan sıralamada, bölümün başında, ortasında ve sonunda kontrol eder. Kaynak paketinde `python -B scripts/stages_test.py target/windows/release/sql-witness.exe` ile yinelenebilir.

## Küme işlemleri ve ilişkili alt sorgular

[İlk sorgu](examples/membership-before.sql) `INTERSECT` ile iki dalın ortak satırlarını, [ikinci sorgu](examples/membership-after.sql) `EXCEPT` ile sol dalda kalıp sağ dalda bulunmayan satırları seçer. İki dalın sütunları konuma göre eşleştirilir. Satır kimliği yardımcı sorgunun dışında tutulur, böylece aynı değere sahip iki kayıt farklı sonuçlar üretmez.

- [SQLite](SQL-Witness-Sets.html#lineage) ve [PostgreSQL](SQL-Witness-Sets-Postgres.html#lineage) raporlarında **holds · [81]** deneyine bak. 2 numaralı işlem için 50 tutarı ilk sonuçtan çıkar ve ikinci sonuçta görünür. 82 numaralı kaydın tutarı 51 olduğu için aynı kimliğe rağmen eşleşmez.
- Kök işlem `EXCEPT` ise aday taraması sol daldan başlar. İki sorguda da bulunmayan anahtarı araştırmak için `--focus "[2]" --column amount --all-effects` kullan. İç aşamalarda tamamen kaybolmuş satırların engelleyicileri her zaman bulunamaz. PostgreSQL’de `INTERSECT ALL` ve `EXCEPT ALL` desteklenir. Sonucun seçilen anahtara göre benzersiz kalması gerekir.
- `discovery[].intersects`, `excepts` ve `subqueries` sayaçları çözümlenen aşamaları bildirir. İfade yollarındaki `membership` ve `exclusion`, sağ dalın üyelik veya eleme koşuluna katkısını gösterir.
- İlişkili alt sorgularda doğrudan skaler hesaplar, `EXISTS`, `NOT EXISTS`, `IN` ve `NOT IN` için aday aranır. Dış SELECT ve her iç SELECT tek bir fiziksel tablodan okumalıdır. Farklı takma adlar ve `x.team = e.team AND x.id <= e.id` gibi açıkça nitelenmiş karşılaştırmalar kullan. İkinci iç içe düzey, iç JOIN, CTE ile birleşik ilişkili sorgular, pencere, GROUP BY, HAVING ve LIMIT bu aday yolunun dışındadır. Özellikle olumsuz koşullarda aday listesi sonucu etkileyebilecek bir üst kümedir. Etkiyi kayıt deneyi doğrular.

## Bir kayıttan tüm sonuç hücrelerine

[Örnek veride](examples/effects.sql) 1 numaralı tutar 100’den 125’e çıkarıldığında iki sorgunun 2 numaralı bakiyesi 150’den 175’e yükselir. [Birikimli toplam](examples/effects-before.sql) 3, 4 ve 5 numaralı bakiyeleri de değiştirir. [İki satırlık pencere](examples/effects-after.sql) bu üç bakiyeyi korur. Her iki sorguda da 1 numaralı tutar ve bakiye değişir.

| Seçenek | İşlev |
|---|---|
| `--lineage --all-effects --source 'entries=[1]'` | Kaynak tablonun anahtarını doğrudan seçer. Birleşik anahtarda değerleri birincil anahtar sırasıyla yaz. |
| `--lineage --all-effects --focus "[2]" --column balance --trace-rows 2` | Odak hücresinden aday seçer, sonra seçilen her kaydın etkisini tüm sonuçta ölçer. |
| `--vary entries.amount=125,150` | Tek kaydı başlangıç durumundan her farklı tamsayıya ayrı değiştirir. En fazla sekiz değer kabul edilir. |
| `--show-keys` | Kaynak ve sonuç anahtarlarını, eski ve yeni değerleri açar. Varsayılan rapor bunları gizler. |

`--source` ile `--focus` birbirini dışlar. Tam taramada `--focus-only` kapalı olmalıdır. `--limit` ileriye dönük tek kayıt deneylerinin sonuç listesini kısaltmaz. `--max-rows` sınırı her sorguda geçerlidir. Toplam 250.000 hücre değişikliği aşılırsa işlem hata verir ve kısmi rapor üretmez.

`lineage.record_effects[]` içinde `source` kaynak dizisinin indeksidir. `action` alanı SQLite için `delete`, PostgreSQL için `exclude`, değer deneyi için `update` olur. `valid=false` geçersiz deneyi belirtir. `changes[0]` ilk sorgunun, `changes[1]` ikinci sorgunun sonuç anahtarı dışındaki hücrelerini içerir. Her hücrede `before.present` ve `after.present` satır kaybını veya yeni satırı gösterir. Var olan SQL NULL hücresinde `present=true` kalır. Anahtar değişirse eski anahtarın kaybı ve yenisinin eklenmesi ayrı görünür.

`--counts-only` ile `record_trials`, `record_rejected`, `affected_sources` ve `affected_cells` döner. Hücre sayısı iki sorgudaki tüm deneylerin toplamıdır. Aynı hücre iki deneyde etkilenirse iki kez sayılır. `--depth` birlikte çıkarılan kayıtların odak hücresine etkisini incelemeye devam eder. `record_effects` yalnızca tekil deneyleri kapsar. `--fail-on lineage` mevcut sütun kökeni ve kaynak kümesi değişikliği ölçütlerini korur.

## Gruplu pencere için bölüm seçimi

```sql
SELECT zone, bucket AS slot,
       CAST(SUM(SUM(amount)) OVER (
           PARTITION BY zone ORDER BY bucket ROWS 1 PRECEDING
       ) AS BIGINT) AS total
FROM scale_units
GROUP BY zone, bucket
HAVING COUNT(*) = 4
```

Bu örnekte `--key zone,slot --focus "[144,250000]" --focus-only` ile 144 numaralı bölümdeki gruplar önce hesaplanır. Seçili grup ve önceki grup toplamı belirler. Önceki grubun bir üyesi çıkarılınca o grup `HAVING` koşulunu kaybeder. Sorgunun yeniden çalıştırılması pencereye giren diğer grubu da hesaba katar.

`lineage.discovery[].partition_filter` alanı iki değer alabilir.

- `key` seçili anahtarın bölüm sütununu doğrudan içerdiğini gösterir. Diğer anahtar koşulları pencere hesaplandıktan sonra uygulanır.
- `lookup` seçili grup anahtarını taşıyabilecek bölümlerin kaynak tablodan arandığını gösterir. Aynı anahtar birden fazla bölümde bulunabilir. NULL değerli bölüm de korunur. Sonuç anahtarının benzersizliği yine denetlenir.

Tek bir tablodan okuyan, açık sütunlarla gruplayan ve tüm pencerelerinde aynı tek sütunla bölümleyen sorgular uygundur. Anahtar alanları doğrudan gruplama sütunlarından gelmelidir. JOIN, farklı pencere bölümleri, karmaşık ifadeler veya DISTINCT gibi durumlarda bu alan yer almaz. Motor desteklenen genel çözümleme yolunu kullanır. `--focus-only` olmadan ana karşılaştırma tüm çıktı anahtarlarını kapsar.

Sık kullanılan bu örnekte `(zone, bucket, amount)` indeksi bölüm seçimini ve grup hesabını hızlandırdı. SQL Witness kullanıcı veritabanında indeks oluşturmaz. [Yük testini](PERFORMANS.md) kendi verinin dağılımına uyarlayarak maliyeti kontrol et. SQLite deneme kopyası için 128 MiB sınırı geçerlidir.

## Özyinelemeli CTE ve gruplu pencere

[Örnek veride](examples/tree.sql) 10 numaralı kökten başlayan dalların seviye toplamları 100, 200, 100 ve 0’dır. Son seviye `HAVING SUM(amount) > 0` ile elenir. [Artan](examples/tree-before.sql) ve [azalan](examples/tree-after.sql) sıralamada 1. seviyenin toplamı 300’dür.

| İncelenen kayıt | Artan sırada | Azalan sırada |
|---|---:|---:|
| Kaynak adayları | 10, 20, 30 | 10, 20, 30, 40, 50 |
| 10 çıkarsa | Hücre yok | Hücre yok |
| 20 çıkarsa | 180 | 110 |
| 40 çıkarsa | 300 | 230 |

20 çıkarıldığında onun altındaki 40 da kökten erişilemez hale gelir. Bu nedenle ikinci toplam 190 azalır. [SQLite](SQL-Witness-Tree.html#lineage) ve [PostgreSQL](SQL-Witness-Tree-Postgres.html#lineage) raporlarında adayları seçerek her iki etkiyi gözlemleyebilirsin.

Windows paketini çıkar ve kök dizininde PowerShell aç. Aşağıdaki örnek Python ile yeni bir `tree.sqlite` dosyası oluşturur. Aynı adlı bir dosya varsa boş bir çalışma dizininde paketi yeniden aç.

~~~powershell
python -c "import sqlite3,pathlib; db=sqlite3.connect('tree.sqlite'); db.executescript(pathlib.Path('examples/tree.sql').read_text()); db.close()"
.\sql-witness.exe audit --db tree.sqlite --before examples/tree-before.sql --after examples/tree-after.sql --key level_no --column total --lineage --focus "[1]" --focus-only --max-rows 1 --worlds 1 --trace-rows 5 --depth 2 --show-keys --html tree.html --fail-on lineage
~~~

Bu örnekte çıkış kodu 1 beklenir. Her iki sorgu için `lineage.discovery` içindeki `recursive_ctes` ve `grouped_windows` sayaçları 1’dir. `changed_paths` içinde `total` yer alır. Beş aday üzerinde toplam 15 tekli ve ikili deney yapılır.

- Başlangıç sorgusunu `UNION` veya `UNION ALL` ile tek bir özyinelemeli SELECT izlemelidir. Bu adım CTE’ye FROM veya JOIN içinde bir kez doğrudan başvurur. Özyinelemeli adımda gruplama, DISTINCT ve pencere hesapları desteklenmez. Bunları CTE’yi okuyan sorguya koy.
- Geri izleme tüm ara sütunları karşılaştırır ve aynı ara satırı tekrar izlemeyi önler. Aynı sonucu veren farklı dallar aday sayısını artırabilir. İfade yolları döngüyü sonlu biçimde özetler. `UNION ALL` kullanırken asıl sorgunun sonlanmasını sağlayan koşulu ekle. `--depth` yalnızca birlikte sınanacak kayıt sayısını belirler.
- Gruplu pencerede motor önce geçerli grupların pencere sınırlarını bulur, ardından grup üyelerini kaynak anahtarlarına bağlar. Bir grubu değiştirmek pencereye başka bir grubu getirebilir. Adaylar başlangıç sonucuna dayanır. Ölçülen etki, her deneyde sorgunun yeniden çalıştırılmasıyla belirlenir.

## Çözümleme kapsamı

Çözümleme açık sütun listeli CTE’leri ve desteklenen doğrusal özyinelemeyi, adlandırılmış alt sorguları, açıkça nitelenmiş dış başvuruları olan skaler alt sorguları, CASE, CAST, aritmetik, desteklenen işlevler ve adlandırılmış ya da satır içinde tanımlanan pencereleri kapsar. Birden fazla tabloda açıkça nitelenmemiş alanlar, karşılıklı özyineleme, yıldızla tüm alanları seçme ve pencere devralma desteklenmez. Sorgu 16 KiB veya 512 sözcüksel birim sınırını geçerse bu ek çözümleme atlanır. Veritabanından gelen sütun bilgisi ve ölçülebilen kayıt etkileri kullanılmaya devam eder.

## Belirli bir hücre

PowerShell 7 örneği, örnek şemadaki TR bölgesinin toplamını seçer.

~~~powershell
.\sql-witness.exe audit --db shop.sqlite --before examples/audit-before.sql --after examples/audit-after.sql --key region --lineage --column total --focus '["TR"]' --depth 3 --show-keys --html tr.html
~~~

- `--key` sütunlarının sırasıyla JSON dizisi ver. Örneğin `--key region,id --focus '["TR",101]'`. Sayı ve metin anahtarları ayrıdır. Bir karşılaştırma tarafında satır veya sütun yoksa bu durum SQL NULL değerinden ayrı gösterilir.
- `--column` sonuç anahtarı dışındaki bir alanı seçer. Aynı takma ada sahip alanlar karşılaştırılır. Bu sütuna değer sağlayan tablolar, yalnızca birleşim koşulunda kullanılan tablolara göre önce incelenir.
- Varsayılan olarak 10 hücre gösterilir. `--limit` ile en çok 100 odak hücresi seçilir. `--limit 0` odak görünümünde yalnızca metaveriyi bırakır. Aynı seçenek standart rapordaki örnek sayısını da belirler. `--all-effects` ile üretilen kayıt etkisi listesi bu sınırdan bağımsızdır.
- SQLite, tablolardan anahtar sırasına göre dönüşümlü olarak en çok 8 kayıt seçer. `--trace-rows` üst sınırı 16’dır. `--focus` bütçe aşıldığında anahtara uyan adaylara öncelik verir. `--trace-rows 0` kayıt deneylerini kapatır. Bu kipte yalnız sütun kökeni ve sorgu bağımlılıkları görülür.
- SQLite için `--depth` varsayılan 2, aralık 1–3. 16 kayıtta en çok 696 tekli, ikili ve üçlü küme denenebilir. Bu maliyet karşı örnek aramasının `--worlds` bütçesinden ayrıdır. Kayıt deneyleri için [audit sınırları](AUDIT.md) geçerlidir.
- `--show-keys` olmadan hücre değerleri ve kayıt kimlikleri gizlenir. Şema, tablo ve alan adları görünebilir. Yalnız sayaç için `--counts-only` kullan. Komut satırındaki odak değerlerinin kabuk geçmişine girebileceğini unutma.

## Büyük tablolarda odak seçimi

[SQLite](SQL-Witness-Focus.html#lineage) ve [PostgreSQL](SQL-Witness-Postgres.html#lineage) örneklerinde 100.003 ödeme var. İlk 100.000 kayıt başka bir bölgenin ödemeleri. İki sorgu da TR bölgesinin 7 numaralı müşterisi için 1.000 döndürür. Kaynak filtresinde üç kaydı tek tek seçerek etkilerini görebilirsin.

| Dışlanan ödeme | İlk sonuç | Yeni sonuç |
|---|---:|---:|
| 100001 | 600 | 1.000 |
| 100002 | 400 | 400 |
| 100003 | 1.000 | 600 |

~~~powershell
sqlite3 payments.sqlite ".read examples/focus.sql"
.\sql-witness.exe audit --db payments.sqlite --before examples/focus-before.sql --after examples/focus-after.sql --key region,customer --focus '["TR",7]' --lineage --column total --trace-rows 3 --depth 2 --focus-only --show-keys --html odak.html
~~~

`--focus` tam sonuç karşılaştırmasını korur. `--focus-only` karşılaştırmayı, deneyleri ve SQLite karşı örnek aramasını tek anahtara indirir. Diğer satırlar ve onların benzersizliği denetlenmez. JSON raporunda `scope=focus_only` görünür. Bu kipte sonuç filtresi veritabanında uygulanır. `--max-rows` filtrelenen sonuçlara uygulanır. Veritabanının taradığı satır sayısı sorgu planına bağlıdır. SQLite kayıt deneylerinde 128 MiB kopya sınırı sürer.

Doğrudan seçilen anahtarlar, birleşimler ve WHERE ile aday kimlikler bulunur. Adaylar tablolar ve iki sorgu arasında dönüşümlü seçilir. Tekrarlanan kimlikler tek deneme hakkı kullanır. Bir kaydın aday olması hücreyi etkilediğini kanıtlamaz. Başka satırların etkili olabildiği pencere işlevleri ve LIMIT gibi yapılarda bazı etkiler kaçabilir.

- `prioritized` odak anahtarından seçilen kayıt sayısıdır. `sampled` tüm kaynakların incelenmediğini bildirir. `candidate_truncated` toplanan odak adaylarının bütçeyi aştığını gösterir.
- SQLite normal kipinde çözülemeyen sorgular genel örneklemle devam eder. Kalan bütçe de genel örneklemle doldurulur. `--focus-only` için anahtar sütunlarının ve sorgu aşamalarının çözümlenebilmesi gerekir.
- [Odak testi](focus-validation.json) altı denemeyi, sonuçları ve SQLite dosyasının değişmediğini denetler. [PostgreSQL matrisi](postgres-validation.json) aynı veri kümesini dört sunucu sürümünde sınar.

## PostgreSQL

~~~powershell
.\sql-witness.exe postgres --host db.example.org --database reporting --user report_reader --before old.sql --after new.sql --key id --lineage --column amount --show-keys --html pg.html
~~~

[Bağlantı ayarları](POSTGRESQL.md) geçerlidir. PostgreSQL için anahtarlı kip gerekir. Varsayılan inceleme metaveri ve ifade yollarını kapsar. `--focus` ile pozitif `--trace-rows` verildiğinde [salt okunur dışlama deneyi](POSTGRESQL.md) açılır. Doğrudan projeksiyonlarda takma adlar özgün sütunla eşleşebilir. Bir ifadenin kaynakları eksikse tahmin edilmez. Tam türetim geçmişi veya tüm ara hesaplama adımları sunulmaz.

## Otomasyon

`--lineage --fail-on lineage` iki farklı gözlemde 1 döndürür.

1. Aynı adlı bir çıktı sütunu için iki motor yanıtı da doğrudan kaynak bildirdi ve bu kaynaklar farklı.
2. İki sorguda da bulunan seçili hücreyi etkileyen en küçük kayıt kümeleri farklı. SQLite silme deneyleri ve PostgreSQL dışlama deneyleri kendi yöntemlerine göre değerlendirilir.

Bu denetim etki miktarlarını karşılaştırmaz. Yalnızca bir tarafta kaynağın çözülememesi tek başına fark sayılmaz. Kaynak ve sonuç farklarını birlikte denetlemek için `--fail-on any` kullan. `--strict --fail-on lineage` doğrulanan fark yokken kesilmiş hücre listesi, örneklenmiş kaynaklar, eksik hücre veya yalnız metaveriyle çözülemeyen seçili hücre için 2 döndürür. 0 kodu, incelenen kapsamda doğrulanmış kaynak farkı bulunmadığı anlamına gelir.

JSON'da `lineage.queries` ilk ve yeni sorguya ait metaveriyi içerir. `changed_origins` doğrudan kaynağı değişen sütun adlarını, `changed_effects` etkileri farklı olan hücrelerin sıfırdan başlayan indekslerini taşır. `cells[].effects[0]` ve `[1]` içindeki kaynak indeksleri `lineage.sources` dizisine bağlanır. `display` değerleri büyük tamsayılarda hassasiyeti korumak için metindir. `present` hücrenin varlığını belirtir.

[Bağımsız sınama](lineage-validation.json) dokuz kayıt ile 16 sonuç hücresini kapsar. Python uygulaması her geçerli alt kümeyi kendi hesaplar. Kaynak paketindeki `python -B scripts/lineage_test.py target/windows/release/sql-witness.exe` komutu miktarları, kayıt kümelerini ve kaynak dosyanın değişmediğini denetler.
