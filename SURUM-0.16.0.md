# SQL Witness 0.16.0 · Sürüm notları

[0.16.0 kararlı sürümü](https://github.com/onerkoray/sql-witness/releases/tag/v0.16.0) · [Canlı örnek](https://sqlwitness.korayoner.dev/#impact-preview) · [Açık kaynak dizini](https://oss.korayoner.dev/#sqlwitness)

## Yenilikler

- **PostgreSQL WAL** ile uygulama tablolarına günlük tetikleyicisi eklemeden tamamlanan değişiklikleri izle. [Kurulum](IZLEME.md#wal) ayrı bir çoğaltma rolü ve her durum dosyası için özel bir pgoutput yuvası gerektirir.
- **Sorgular arası etki** raporunda hangi tabloların değiştiğini, hangi sorguların yeniden çalıştığını ve hangi hücrelerin etkilendiğini gör. PostgreSQL'de tetikleyici günlüğü, SQLite'ta tablo özeti seçeneği de vardır.
- **Geniş kaynak taraması** tek tamsayı anahtarlı, desteklenen tek tablo sorgularında 4.194.304 adaya kadar çalışır. [Yerel ölçümler](tracking-validation.json) SQLite için bu sınırı, [PostgreSQL deneyi](web/impact-validation.json) iki milyon adayı kapsar. Bulunan en küçük açıklama, daraltılmış kayıt kümesi için geçerlidir.

## 0.15.0'dan geçiş

Önceki uygulamayı ve raporları sakla. Mevcut karşılaştırma komutlarını değiştirmek gerekmez. Yeni takip özelliğini denemek için [örnek sorguları](examples/pg-wal.json) ve yeni bir durum dosyası kullan. İlk tam ölçümden sonra bir satırı değiştirip ölçümü tekrarla. `--ack-wal` olmadan sunucudaki konum ilerlemez. Yuva boşta kaldığında da disk tüketebilir.

`--ack-wal` etkinse yerel kayıt tamamlandıktan sonra onay gönderilir. Takip için kalıcı ve yedekli bir dizin seç. Eski bir durum dosyasını ilerlemiş bir yuvayla eşleştirme. Geçmiş kaybolduğunda yeni bir tam ölçüm gerekir. Önceki aralığın olayları bu yolla geri getirilemez.

## Doğrulama ve sınırlar

- [PostgreSQL 16–19 sonuçları](postgres-validation.json) her sürümde sekiz yazıcının 4.000 işlemle yaptığı 64.000 değişikliği, geri almaları ve aynı satıra 400 ayrı güncellemeyi denetler. [PostgreSQL 19 özeti](wal-validation.json) son ölçüm ile bağımsız tam hesaplamanın eşleşmesini raporlar.
- İki anlık görüntü arasındaki net değişiklikler ve etkilenen tablolar belirlenir. Bu ölçüm tek başına hangi satırın değişikliğe neden olduğunu kanıtlamaz. Bunun için [nedensel analizi](NEDENSELLIK.md) kullan.
- Deneyler yerel ve sentetiktir. Canlı trafik, uzun kesinti sonrası birikimin eritilmesi ve disk büyümesi için kapasite garantisi vermez. Windows uygulaması imzasızdır. ZIP dosyalarının SHA-256 değerlerini aynı sürümün `SHA256SUMS.txt` kaydıyla karşılaştır.

## Geri dönüş

Ölçüm zamanlayıcısını durdur. Son durum dosyasını sakla ve kullanılan yuvanın sahibini doğrula. Yuva tutulacaksa disk kullanımını izlemeyi sürdür. Yuva bırakılırsa geçmişin yeniden okunamayacağını hesaba kat. Önceki karşılaştırma komutlarını [0.15.0 paketiyle](https://github.com/onerkoray/sql-witness/releases/tag/v0.15.0) çalıştırabilirsin. 0.15.0, yeni takip dosyasını veya WAL seçeneklerini kullanmaz.
