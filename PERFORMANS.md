# SQL Witness 0.13.0 · Yerel veri kökeni yük testi

Windows 11 x64 · 16 mantıksal işlemci · release derlemeleri · sentetik veri

## 100.000 satırda sürüm karşılaştırması

Aynı veritabanı ve aynı sorgular üzerinde 0.10.0 ve 0.13.0 sırayla çalıştırıldı. Gruplu pencere için medyan süre SQLite’ta %72,55, PostgreSQL’de %69,50 azaldı. Özyinelemeli sorgu bu değişiklikten etkilenmeyen kontrol örneğidir. Tüm süreler milisaniye cinsinden istek başına medyandır.

| Veritabanı | İş yükü | 0.10.0 tek istemci | 0.13.0 tek istemci | 0.13.0 iki istemci |
|---|---|---:|---:|---:|
| SQLite | Özyinelemeli CTE | 43,75 | 42,89 | 46,17 |
| SQLite | Gruplu pencere | 894,01 | 245,45 | 251,03 |
| PostgreSQL 19.0 | Özyinelemeli CTE | 110,81 | 110,14 | 108,44 |
| PostgreSQL 19.0 | Gruplu pencere | 1.277,75 | 389,65 | 415,24 |

[SQLite ölçümleri](load-sqlite.json) · [PostgreSQL ölçümleri](load-postgres.json)

- Her sorgu ve sürüm için bir ısınma ve beş sıralı çalışma yapıldı. Sürümlerin sırası her turda değişti. 0.13.0 ile ayrıca iki işçi dört istek çalıştırdı. Her motor için 20 güncel ve 12 önceki sürüm doğrulaması yapıldı. Isınma süreleri tablodan çıkarıldı.
- İlk sorgu 100000 numaralı kayıttan köke giden 10 kaydı bulur. İkinci sorgu dörderli grupları 16 bölüme dağıtır. `HAVING COUNT(*)=4` sonrasında 24999 ve 24983 numaralı gruplardan sekiz aday gelir. Her iki sürümde de birincil anahtar, `parent_id` ve `(zone, bucket)` indeksleri vardır.
- Sorgu çifti aynı SQL’i kullanır. Adaylar, başlangıç toplamı ve her kayıt çıkarıldıktan sonra beklenen hücre kaybı ya da yeni toplam Python ile bağımsız hesaplandı. Yeni sürümde gruplu pencere sorgusunun `lookup` yolunu kullandığı kontrol edildi.

## İki milyon satırda indeks ve eşzamanlılık

Aşağıdaki deney yalnızca 0.13.0 kullanır. Aynı birincil anahtarlı tabloya `(zone, bucket, amount)` indeksi eklenmeden önce ve sonra ölçüm yapıldı. Dört ve sekiz istemci deneyleri de ek indeksle çalıştı. Son sütun dışındaki sayılar istek başına medyan milisaniyedir.

| Motor | Yalnız PK · 1 | İndeksli · 1 | İndeksli · 4 | İndeksli · 8 | 8 istemciyle istek/sn |
|---|---:|---:|---:|---:|---:|
| SQLite | 2.018,17 | 193,49 | 254,17 | 415,46 | 18,14 |
| PostgreSQL 19.0 | 3.243,88 | 252,68 | 310,87 | 463,25 | 15,53 |

[SQLite ham süreleri](scale-sqlite.json) · [PostgreSQL ham süreleri](scale-postgres.json) · [Test kodu](scripts/scale.py)

- 500.000 grup, 256 bölüme dağıtıldı. Aynı odak hücresi `[144,250000]` için artan ve azalan sıralı pencereler karşılaştırıldı. Anahtar bölümü içerdiği için `key` yolu çalışır. Her istekte iki sorgu için sekizer adayın birleşimi olan 12 farklı kaynak kaydı tek tek sınanır. Her iki yönün sonuçları, pencereye yeni giren üyeler ve ortadan kalkan hücreler doğrulanır.
- Her indeks düzeninde bir ısınma ve üç sıralı istek, ardından indeksli tabloda 4 ve 8 eşzamanlı işçiyle ikişer tur çalıştırıldı. İşçiler her turun başında birbirini bekler. Motor başına 32 çalıştırmanın tamamı doğrulandı. İstek/sn, o işçi sayısındaki toplam tamamlanma süresinden hesaplandı.
- İki milyon satırlık testin anahtarı, bölüm dağılımı, indeksleri ve sorgu çifti ilk deneyden farklıdır. Tablolar arasında satır sayısına dayalı ölçekleme oranı çıkarılamaz.

## Ölçüm sınırları

`--explain` alt küme taraması bu sürelerin dışındadır. Bu süreler odak anahtarını izleyen sorgulara aittir. `--all-effects` seçeneği her tekil deneyde iki tam sonuç kümesini karşılaştırır. İşlem süresi ve bellek tüketimi çıktı büyüklüğüne bağlıdır. [Kayıt etkisi testi](effects-validation.json) küçük örnekte doğruluğu denetler.

Yeni CLI süreci, bağlantı, aday seçimi, tekli etki deneyleri ve JSON üretimi süreye dahildir. Veri ve indeks oluşturma ile Python doğrulaması ölçüm dışındadır. PostgreSQL yerel TCP ve doğrulanmış TLS kullanır. SQLite özel bir kopyada çalışır. Her testte SQLite dosyasının SHA-256 değeri veya PostgreSQL tablosunun satır sayısı ve sütun toplamları yeniden kontrol edilir.

`--focus-only --max-rows 1 --depth 1` tek hücreye odaklanır. Küçük örneklem ve tekrar eden aynı odak, üretimdeki p95 veya p99 gecikmesini, sürdürülebilir kapasiteyi, farklı odakların dağılımını ya da eşzamanlı yazma trafiğini ölçmez. [PostgreSQL 16–19](postgres-validation.json) üzerinde uyumluluk denendi. PostgreSQL performansı yalnızca 19.0 üzerinde ölçüldü.

## Tekrarla

Kaynak paketinin kökünde Python 3.10+ ve derlenmiş CLI ile çalıştır. Eski sürüm karşılaştırması için 0.10.0 paketindeki programı ayrı bir dizine çıkar. Yalnızca güncel sürümü ölçmek için `--baseline $old` bölümünü kaldır. PostgreSQL betiği geçici bir yerel küme ve test rolü oluşturur. Komutlar ilgili JSON dosyalarını günceller.

~~~powershell
$exe = ".\target\windows\release\sql-witness.exe"
$old = ".\previous\sql-witness.exe"
python -B scripts/qualification.py $exe --load --baseline $old
python -B scripts/scale.py $exe
python -B scripts/postgres_test.py $exe --pg-bin "C:\Program Files\PostgreSQL\19\bin" --openssl "C:\Program Files\Git\usr\bin\openssl.exe" --example-report --load --baseline $old --scale
~~~
