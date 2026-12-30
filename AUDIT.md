# SQL Witness · Birleşik sorgu incelemesi

İki raporun sonuçlarını ortak anahtarla eşleştir, her kaynak kaydının etkisini ölç, olası veri düzenlerini küçükten büyüğe dene. Adımlar aynı SQLite kopyasında çalışır. Örnekteki kayıtlar sentetiktir.

~~~powershell
.\sql-witness.exe audit --demo --lineage --depth 3 --show-keys --html inceleme.html
~~~

[Hazır raporu aç](SQL-Witness-Audit.html) · [Önceki sorgu](examples/audit-before.sql) · [Yeni sorgu](examples/audit-after.sql)

İki sorgu da TR için 3 sipariş ve 1.250 birim veriyor. 101 numaralı siparişi tek başına çıkarırsak toplamlar 750 ve 250 olur. Bu denemede siparişe bağlı iki etiket boşa düştüğü için sonuç yalnızca etki ölçümüdür. Ayrı aramada tek başına 101 numaralı sipariş ve sıfır etiket yeterlidir. İlk raporda bir satır kalır. JOIN kullanan yeni raporda hiç satır kalmaz. Bu düzen yabancı anahtar denetiminden geçer ve ikinci çalıştırmada doğrulanır.

## Kendi raporun

~~~powershell
.\sql-witness.exe audit --db shop.sqlite --before examples/audit-before.sql --after examples/audit-after.sql --key region --trace-rows 8 --worlds 256 --show-keys --html audit.html
~~~

- İki güvenilir UTF-8 dosyasının her biri tek, parametresiz, kararlı bir SELECT içermeli. Sütun adları benzersiz olmalı. Çıktıdaki sıra önemsiz. Birden çok anahtar alanı için örneğin `--key region,month` kullan.
- Anahtarlar benzersiz TEXT veya INTEGER olmalı. Anahtar dışındaki alanlarda NULL, TEXT, INTEGER ve sonlu REAL desteklenir. Sayılar doğrudan karşılaştırılır. BLOB kabul edilmez. Anahtarın tekrarlanması anlamlıysa üç sütunlu `check` kipini kullan.
- `difference` eklenen, silinen ve değişen satırları, ortak sütunlardaki hücre farklarını ve sütun adlarındaki değişimi gösterir. `unchanged` ortak alanları eşleşen kayıtları sayar. Sütun ekleme ve çıkarma ayrıca değerlendirilir. `--limit` her karşılaştırmadaki örnek sayısını belirler.
- `--trace-rows 0` ile salt okunur sonuç karşılaştırması yapabilirsin. Diğer kiplerde 128 MiB sınırı olan bir bellek kopyası oluşturulur. `--show-keys` ham kimlik ve hücre değerlerini gösterir. Varsayılan JSON tablo ve sütun adlarını içerir. CI günlüklerinde yalnız sayıları ve durum bilgisini almak için `--counts-only` kullan. HTML dosyası mevcut dosyanın üzerine yazılmaz.
- `--fail-on any` başlangıç farkında ve doğrulanmış karşı örnekte 1 döndürür. `--strict` bulgu yokken eksik taramada, kaynak bulunamadığında veya iki sonuç da boşken 2 döndürür. Kullanıcı özellikle `--trace-rows 0` seçtiğinde kaynak aranmaz. Hatalar 2 döndürür. CI bu kodu başarılı inceleme olarak kabul etmemeli.

## Kaynak etkisi

[Veri kökeni kılavuzu](VERI-KOKENI.md) seçili hücreleri, birlikte çıkarılan kayıtları ve CI denetimini açıklar.

SQLite'ın sorgu hazırlığı sırasında bildirdiği tablo okumaları izlenir. Varsayılan bütçe 8 kayıttır. Büyük tablolarda `--focus` kullanıldığında seçilen anahtara uyan kayıtlar önceliklidir. Kalan yerler tablolar arasında dönüşümlü olarak anahtar sırasına göre doldurulur. `--focus-only` kullanıldığında sonuç farkı, etki ve sonlu arama yalnız seçilen sonuç anahtarını kapsar. `--trace-rows` üst sınırı 16. Birincil anahtar yoksa görünür rowid kullanılır. Rowid başka bir kopyada değişebilir. Görünümün altındaki normal tablolar incelenir. Tetikleyici içeren veya sanal kaynak tablolarla yalnız sonuç karşılaştırmasını kullan.

Her seçilen kayıt diğerleri sabitken kopyadan çıkarılır. `impact` her sorgu için ayrı ayrı değişen sonuç anahtarlarını ve alanları gösterir. Tek kaydın çıkarılması sonucu değiştirmiyorsa başka kayıtlar onun etkisini örtüyor olabilir. Bu ölçüm tam türetim geçmişini vermez. Zincirleme silme uygulanmaz. `constraints_valid=false` işaretli bir müdahale geçerli bir karşı örnek sayılmaz.

## Tek kaydın yetmediği hata

~~~powershell
.\sql-witness.exe audit --db shop.sqlite --key id --before examples/pair-before.sql --after examples/pair-after.sql --vary orders.amount=507 --show-keys
~~~

Örnek siparişlerde hiçbir tutar 507 değildir. İlk sorgu 507 tutarlı siparişleri sayar, ikinci sorgunun sayacı 1 ile sınırlıdır. Tek bir kaydı değiştirmek fark üretmez. Motor, iki siparişin tutarı birlikte 507 olduğunda 2 ve 1 sonuçlarını doğrular.

Her seçili kayıt için çıkarma, koruma ve varsa tek sütundaki alternatif tamsayılar denenir. En çok sekiz alternatif verilebilir. Yeni kayıt üretilmez. Seçilmeyen kayıtlar sabit kalır. Önce en az sayıda seçili kaydı tutan düzenler taranır. Satır değişiklikleri sırayla uygulanır. SQLite tarafından reddedilen veya son yabancı anahtar kontrolünden geçmeyen denemeler ayrı sayılır. Örneğin anlık benzersizlik ihlali gerektiren bir değer takası atlanabilir. Başlangıçtaki yabancı anahtar ihlali incelemeyi durdurur.

| Arama durumu | Anlamı |
|---|---|
| verified | Geri alma kontrolü ve ikinci çalıştırma geçti. En az sayıda seçili kayıt tutan, uygulanabilir örneklerden biri bulundu. |
| matched_in_domain | Tanımlanan seçenekler tükendi. Çalıştırılabilen düzenlerde fark görülmedi. |
| budget_exhausted | En çok 4.096 olabilen deneme sınırı doldu. Varsayılan 256. |
| already_different | Başlangıçta fark var. Kaynak etkisi ölçüldü, yeni örnek aranmadı. |
| no_sources / disabled | Kaynak kaydı bulunamadı veya yalnız sonuç karşılaştırması seçildi. |

`sampled=true` seçilmeyen kayıt bulunduğunu gösterir. Hiçbir durum genel SQL eşdeğerliği kanıtlamaz. Tarayıcıdaki sabit JOIN örneği 64 alt kümenin tamamını inceler. CLI ilk doğrulanmış örnekte durur.
