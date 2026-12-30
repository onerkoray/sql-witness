# SQL Witness 0.15.0 · Hangi incelemede hangi araç?

Bir raporu değiştirdikten sonra toplam tutuyor. Aynı siparişlerin aynı sayıda hesaba katıldığını ve küçük bir veri değişiminde toplamların hâlâ uyuşacağını kontrol etmek istiyorsun. SQL Witness bu iki soruyu birlikte inceler.

| İş | Belgelenen yaklaşım | SQL Witness ile ilişki |
|---|---|---|
| İki tabloyu veya ortamı karşılaştırma | [SQLMesh Table Diff](https://sqlmesh.readthedocs.io/en/stable/guides/tablediff/) anahtarla eşleştirilen satırları ve sütun farklarını inceler. | audit bileşik anahtarlar ile satır ve hücre farklarını gösterir. check yinelenen katkıları ayrıca sayar. |
| PostgreSQL'de verinin kökenini izleme | [ProvSQL](https://provsql.org/docs/user/introduction.html) sorgu sonucu ile kaynak kayıtlar arasındaki bağı izler. | SQL Witness için kalıcı eklenti gerekmez. İki motorda doğrudan sütun kökenini ve çözümlenebilen SQL yollarını gösterir. [Pencere örneği](SQL-Witness-Window.html#lineage) aynı bakiyenin farklı kayıtlardan nasıl geldiğini gösterir. SQLite kopyasında silme ve [PostgreSQL sorgu girdisinden dışlama](SQL-Witness-Postgres.html#lineage) yoluyla normal izleme sırasında en fazla üç kaydın birlikte etkisini ölçer. [Açıklama modu](NEDENSELLIK.md) 16 seçili kayda kadar daha büyük kümeleri de tarar ve uygun tamsayı sonuçlarda farkı kayıtlara dağıtır. Tam türetim grafiği sağlamaz. PostgreSQL verisi doğrudan veya dosyayla alınır. |
| Şema kısıtları altında eşdeğerlik araştırma | [VeriEQL](https://github.com/VeriEQL/VeriEQL) [sınırlı model doğrulaması](https://arxiv.org/abs/2403.03193) ile sorguları inceler. | SQL Witness SQLite kopyasında seçili kayıt alt kümelerini ve tamsayı seçeneklerini birlikte dener. Her karşı örneği tekrar çalıştırır. Olumsuz sonuç, seçilen adaylar ve denemelerle sınırlıdır. |

Bu araçlara ait bilgiler proje belgelerinden alındı. Aşağıdaki deneylerde yalnız SQL Witness kipleri çalıştırıldı. Ürünler arası hız veya genel doğruluk sıralaması yapılmadı.

[Birleşik incelemenin kapsamı](AUDIT.md) üç yaklaşımın tek bir SQLite iş akışında nasıl kullanıldığını açıklar.

## Filtre değişikliğini bulmak

500 değerli bir kayıtta 488–499 ve 501–512 arasındaki 24 eşik sınandı. Her eşik için iki sorgudan biri eşitliği kabul ediyor. Diğeri katı eşitsizlik kullanıyor. Başlangıçta 24 çiftte de aynı kayıtlar dönüyor. Fark yalnız eşik değeri girilince ortaya çıkıyor.

| Yöntem | Bulunan eşik |
|---|---:|
| Yalnız başlangıç verisi üzerinde kayıt karşılaştırması | 0 / 24 |
| Tek hücrede ±1 birim | 2 / 24 |
| Tek hücrede ±12 birime kadar | 24 / 24 |

Ayrıca aynı sonuç beklenen üç sorgu çifti 24'er değişiklikte eşleşti. Bu örnekler aramanın sınırını göstermek için tasarlandı. Gerçek projelerdeki başarı oranı daha farklı olabilir. ±12 için bir aday en çok 24 değişiklik gerektirir. Deneme bütçesi azalırsa sonuç eksik kalabilir.

## Çok aşamalı kaynak seçimi

[SQLite](SQL-Witness-Window.html#lineage) ve [PostgreSQL](SQL-Witness-Stages-Postgres.html#lineage) örneklerinde 10.005 satırın dördü deney için seçildi. Ölçüm bir bölge, iki birleşim dalı, farklı sıralama yönleri ve tek bir sonuç hücresini kapsar. [36 pencere kontrolü](stages-validation.json) aday kimliklerini bağımsız bir satır sırası hesabıyla karşılaştırır. Aşağıdaki süreler standart katkı karşılaştırmasına aittir.

## Aynı raporu üretme maliyeti

Özyinelemeli CTE ve gruplu pencere sorgularında **kayıt etkisi analizinin** süresi [yerel yük testinde](PERFORMANS.md) ayrıca ölçüldü. Aşağıdaki tablo katkı satırlarının karşılaştırılmasını kapsar.

Windows x64 üzerinde tek grup, artan birincil anahtar ve son kayıtta tek birim fark kullanıldı. Her iki kip aynı sorguları çalıştırdı. Başlangıçta bir sıralı çalıştırma yapıldı. Sonraki dört turda çalıştırma sırası değiştirildi. Veritabanını oluşturma süresi hariç, program başlatma ve JSON çıktısı dahil ölçüldü. Tepe bellek, Windows'un her CLI işlemi için bildirdiği en büyük çalışma kümesidir. Tabloda medyanlar yuvarlandı.

| Her sorgudaki satır ve anahtar | Standart süre | Sıralı süre | Standart bellek | Sıralı bellek |
|---|---:|---:|---:|---:|
| 100.000 · 96 karakter | 239 ms | 105 ms | 47,13 MiB | 7,44 MiB |
| 1.000.000 · tamsayı | 852 ms | 356 ms | 187,00 MiB | 8,68 MiB |

İki kipin tam JSON raporları her turda karşılaştırıldı. Ayrıca 250 grupta metin, sayı, yinelenen satırlar ve tek tarafta bulunan gruplar kullanıldı. Sıralı girdilerde işlemci ve bellek kazancı, sıralama gerektiren sorgularda veya çok büyük fark raporlarında değişebilir.

## Tekrarla

Kaynak paketinde Python 3.10+ ve derlenmiş CLI ile aşağıdaki komutları çalıştır. Windows dışındaki sistemlerde tepe bellek alanı boş bırakılır.

~~~powershell
python -B benchmark.py target/windows/release/sql-witness.exe
python -B verify.py target/windows/release/sql-witness.exe --stress
~~~

[Ham ölçümler](benchmark.json) · [Bağımsız doğrulama](validation.json) · [Sürüm planı](FAZLAR.md)
