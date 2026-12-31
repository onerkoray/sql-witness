# SQL Witness · 1.0 yol haritası

0.17.0 kararlı sürüm · Windows x64 ve kaynak kodu

**Ürün kararı** — İlk kullanıcı, bir SQL raporunun eski ve yeni sürümünü inceleyen geliştirici. Ürün, aynı toplamı veren iki sorgu arasında değişen kayıtları gösterecek. Mümkünse sonucu ayıran tek hücrelik bir değişikliği tekrar çalıştırarak doğrulayacak.

## Hangi aşamadayız?

| Faz | Kapsam | Bitiş ölçütü | Durum |
|---|---|---|---|
| 1 | SQLite karşılaştırması | Sıra değişiminden etkilenmeden kimlik, değer, grup ve tekrar sayısındaki farkı bul. Yanlış tip ve yarım sonuçları reddet. | Windows üzerinde geçti |
| 2 | Karşı örnek üretimi | Tek hücrede seçilen mesafeleri küçükten büyüğe sına. İlk duruma dönüp sonuçları kontrol et. Aynı değişikliği ikinci kez doğrula. | Sınırlı arama geçti |
| 3 | Geliştirici deneyimi | CLI, JSON, HTML, iki sorgu planı, söküp takılabilir veri aktarımı, çevrimdışı örnekler. | PostgreSQL 19 örneği ve SQLite geçti |
| 4 | OSS sayfası ve dağıtım | İki dil, iki tema, gerçek SQL örnekleri, katalog bağlantısı, kaynak ve Windows indirmeleri. | Canlı demo ve katalog bağlantısı doğrulandı |
| 5 | Doğruluk ve ölçek | Bağımsız sonuç karşılaştırması, yazma sırasında tutarlı okuma, tamsayı taşması, 1 milyonuncu kayıtta fark. | Windows x64 ve iki bellek profili geçti. Platform sonuçları GitHub Actions üzerinden izlenir |
| 6 | Daha geniş SQL desteği | Doğrudan PostgreSQL bağlantısı, salt okunur tekrarlanabilir işlem ve sürümler arası doğrulama. | Windows x64 istemcisinde PostgreSQL 16–19 geçti |
| 7 | Gerçek ekiplerde pilot | Üç ekibin ikişer raporunda doğru teşhise kadar geçen süreyi mevcut yöntemle karşılaştır. En az iki ekip ikinci incelemede aracı tekrar kullansın. | Pilot verisi yok |
| 8 | Kararlı sürüm | Paket ve kaynak eşleşmesi, temiz kurulum, işletim sistemi matrisi, bağımsız inceleme, lisans ve yayın kararı. | 1.0 adayı henüz yok |

Bu ölçütler proje için önerilen hedefler. Sürüm numarası, test sonuçlarının yerini tutmaz.

## Faz 5 · 0.3.0 sonuçları

- [Ölçümler](benchmark.json) 100 bin uzun metin ve 1 milyon tamsayı anahtarı kapsıyor. Sıralı ve standart karşılaştırma aynı raporu verdi. Sıradaki deney, çok sayıda farklı grupta rapor belleğini ve SQLite sıralama maliyetini ölçmek.
- Mevcut farktan bağımsız arama, uzak filtre sınırları, geçersiz giriş, bütçe aşımı ve sınırlı JSON çıktısı test edildi. CI iş akışı üç işletim sistemi için tanımlı. Yerelde yalnız Windows x64 çalıştırıldı.
- Bir sonraki platform kontrolü aynı girdilerde grup, tekrar, toplam, deneme ve çıkış kodlarını karşılaştırmalı. Yürütme planı metinleri motor sürümleriyle değişebilir.

## Birleşik inceleme · 0.4.0

- [audit](AUDIT.md) sonuç anahtarı, hücre farkı, kaynak kayıt etkisi ve kısıtları denetlenen sonlu örnek aramasını bir araya getirir. İki kayıt birlikte değiştiğinde ortaya çıkan bir hata, tekrar ve geri alma ile sınandı.

## Veri kökeni · 0.6.0–0.15.0

- [Hücre grafiği](SQL-Witness-Audit.html#lineage) ile doğrudan sütun kaynağı, tekli ve ortak kayıt etkileri, değişen kaynakların CI denetimi eklendi. [Bağımsız doğrulama](lineage-validation.json) 16 hücrede 28 etkiyi doğruladı.
- 0.6.1 sürümünde hesaplanan alanlar için mantıksal SQL yolları eklendi. Birleştirme ve filtre koşulları hücreye değer sağlayan alanlardan ayrı gösterilir.
- 0.7.0 ile [sipariş ve iade örneği](SQL-Witness-Window.html#lineage) eklendi. Sütun sırasına göre birleşen dallar, iç içe sorgular, pencere girdileri ve sıralama yönleri gösterilir. Beş kaynak kaydının 15 tekli ve ikili çıkarma deneyi, aynı bakiyeye ulaşan farklı kayıtları ortaya çıkardı.
- 0.8.0 ile [odaklı kaynak seçimi](SQL-Witness-Focus.html#lineage) ve [PostgreSQL dışlama deneyleri](SQL-Witness-Postgres.html#lineage) eklendi. 100.003 ödemede, iki sorgu için üç kaydın altı alt kümesi sınandı. Tek anahtarlı karşılaştırma ayrıca 100.003 sonuç satırından birini aldı.
- 0.9.0 ile CTE, adlandırılmış alt sorgu, UNION ve pencere aşamalarından aday kimlikleri toplanır. [SQLite](SQL-Witness-Window.html#lineage) ve [PostgreSQL](SQL-Witness-Stages-Postgres.html#lineage) raporlarında her sorgunun adayları ve gözlenen etkiler ayrı gösterilir.
- 0.10.0 ile doğrusal özyinelemeli CTE’ler ve aynı SELECT içinde gruplar üzerinde çalışan pencereler desteklenir. [Yerel yük testi](PERFORMANS.md) 100.000 kayıt üzerinde iki motoru, tek istemciyi ve iki eşzamanlı istemciyi kapsar. PostgreSQL 16–19 üzerinde çevrimli UNION ve grup etkileri doğrulandı.
- 0.11.0 ile gruplu pencerelerde bölüm seçimi eklendi. [İki milyon satırlık yerel sınamada](PERFORMANS.md) iki indeks düzeni ve 1, 4, 8 istemci denendi. İki motor da 12 adayın etkilerini doğruladı.
- 0.12.0 ile INTERSECT, EXCEPT ve tek düzeyli ilişkili sorgularda aday keşfi eklendi. [Hücre etkisi sınaması](effects-validation.json) seçili kayıtların çıkarılmasını ve tamsayı değişikliklerini iki sorgunun bütün sonuçlarında kontrol eder.
- 0.13.0 ile [nedensel açıklama](NEDENSELLIK.md) eklendi. Seçili kaynaklar içinde en küçük kayıt kümelerini bulur, ilkini yeniden sınar ve geçerli tam taramalarda tamsayı sonuçların farkını paylaştırır. [Bağımsız kontrol](causal-validation.json) dört satışın bütün ekleme sıralarını ve daha büyük iki aramayı kapsar.
- 0.14.0 ile sekiz hücreye kadar ortak açıklama, 8.192 adaylı örnekte grup testleriyle daraltma ve güven aralıklı Shapley tahmini eklendi. En küçük küme garantisi seçilen kayıtlarla sınırlıdır.
- 0.15.0 ile en çok 262.144 aday, dört paralel işçi ve sorgular arası etkileşimli grafik eklendi. Seri ve paralel sonuçlar SQLite ve PostgreSQL 16–19 üzerinde doğrulandı.
- 1.0 öncesinde uzun süreli yük, dengesiz bölüm büyüklükleri, diğer işletim sistemleri ve pilot sonuçları açık kalıyor. Canlı üretim ölçümü yapılmadı.

## Faz 6 · PostgreSQL

Doğrudan TLS bağlantısı, salt okunur tekrarlanabilir işlem, JSONL ile eşleşme, eşzamanlı yazma, rol kısıtları, zaman aşımı ve bağlantı kesintisi [dört sunucu sürümünde doğrulandı](postgres-validation.json). [Kullanım kılavuzu](POSTGRESQL.md) örnek komutları içerir. PostgreSQL sorgu girdilerinde kayıt dışlamayı destekler. Fiziksel silme kısıtlarını ve sonlu karşı örnek aramasını kapsamaz. Sonraki aşamada Linux ve macOS istemcilerini doğrula ve pilot vakaları sınıflandır.

## Faz 7 · Pilot ölçümü

| Ölçüm | Nasıl kaydedilir? |
|---|---|
| Teşhis doğruluğu | Kimliği gizlenmiş vaka, beklenen davranış, inceleyenin bulgusu ve ikinci inceleyenin kararı |
| Süre | İncelemenin başlangıcından doğru kaydın bulunmasına kadar geçen dakika |
| Ek iş | Sorguyu üç sütunlu biçime getirme ve raporu temizleme süresi |
| Yanlış alarm | İş kuralına göre beklenen, geliştiriciyi gereksiz incelemeye götüren değişim |
| Tekrar kullanım | İkinci bir gerçek kod incelemesinde aracın gönüllü kullanımı |

Kontrol grubu, aynı sorguları GROUP BY ile sayıp trueup ile inceleyen ekipten oluşabilir. Öğrenme etkisini azaltmak için vaka sırasını değiştir. Pilotta kayıt içeriklerini toplama. Ekip bazında süre ve sonuç yeterli.

## Artımlı takip · 0.16.0

- SQLite içerik özetleri, PostgreSQL tetikleyici günlüğü ve ayrı bir pgoutput yuvası üzerinden değişen tabloları izle. [Kurulum ve sınırlamalar](IZLEME.md).
- [Yazma deneyi](wal-validation.json) tamamlanan işlemleri, geri almayı, çakışan güncellemeleri ve tam hesaplama eşitliğini denetler. Canlı trafik ve uzun süreli disk kullanımı pilotta ayrıca ölçülmelidir.

## Sürekli izleme · 0.17.0

- [Canlı takip](CANLI-IZLEME.md) iki kalıcı PostgreSQL bağlantısı ile çalışır. Bağlantı kopması ve bildirim hatalarından dönüş yerel test kapsamındadır.
- Kalıcı geçmiş, zaman aralığı analizi, koşullu alarmlar, webhook kuyruğu ve Prometheus metrikleri [yerel yük deneyi](soak-validation.json) ve [çoklu izleme testiyle](fleet-validation.json) doğrulanır.
- Uzun süreli yükte disk büyümesi, sorguların çalışma süresi ve kuyrukların birikmesi üretim pilotunda ölçülmelidir.

## Faz 8 · Yayın denetimi

- Windows paketi, kaynak arşivi ve sitenin indirdiği dosyalar aynı sürümü taşımalı. Her sürüm adayı için boyut ve SHA-256 özeti saklanmalı.
- Bir bulgu yanlışlıkla “aynı” gösteriliyorsa veya başarısız sorgu geçerli sayılıyorsa sürüm adayı durdurulmalı. Hata için tekrarlanabilir test eklenmeli.
- İşletim sistemi ve PostgreSQL matrisinde yalnızca geçen yapıların desteği duyurulmalı.
- Kaynak kodu MIT lisanslıdır. Proje adresi https://sqlwitness.korayoner.dev/ olarak belirlendi. Windows arşivi imzasızdır. SHA-256 özetleri sürümle birlikte yayımlanır. Site kitinin lisansı uygulamanın tamamını kapsamaz.
- Bağımsız güvenlik ve kullanılabilirlik incelemesi ile pilot sonucunu sürüm notunda kaydet. Geçmiş kararlı pakete dönüş yolunu dene.

## Kanıtlar ve yöntem

[validation.json](validation.json) ve [verify.py](verify.py) yerel ölçümleri ve yeniden üretimi içerir. 2.000 sentetik grup, 28 sınır örneği ve 1.957 seçili Atlas karşılaştırması farklı test kümeleridir. Bu sayıların toplamı gerçek dünyadaki hata yakalama oranını vermez. Performans ölçümleri aynı Windows bilgisayarında, dosya oluşturma süresi hariç ve süreç başlatma dahil alınmıştır.
