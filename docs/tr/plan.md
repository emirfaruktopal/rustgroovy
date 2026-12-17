# Onaylanan ilk plan

17 Aralık 2026'da onaylanan planın kaydıdır ve sonradan güncellenmez. Güncel
bilgi için [mimari](../architecture.md), [uyumluluk](../compatibility.md) ve
[yol haritası](../roadmap.md) belgelerine bakın.

## Sonuç

Groovy betiklerinin iyi tanımlanmış bir alt kümesini JVM'siz çalıştırmak
yapılabilir. Groovy'nin tamamı gerçekçi değil: Gradle, Jenkins, Spock, Grails
ve `@Grab` JVM olmadan çalışmaz.

## Benzer projeler

- **groovyrs:** JVM'siz Groovy çalıştıran doğrudan rakip, şu an önde. İncelenen
  sürümünde (728e5db) nesne yığınında çöp toplayıcı yok, GDK'nın döndürdüğü
  listeler referans gibi davranmıyor, `resolveStrategy` uygulanmıyor ve komut
  zincirleri ayrıştırılmıyor.
- **cameleer-script:** Gömülü bir Groovy alt kümesi; Integer/Long ayrımı yok.
- **Ristretto:** Rust ile yazılmış bir JVM; Groovy çalıştırdığını belirtiyor.

Kodları okundu ama çalıştırılmadı.

## Teknik zorluklar

- Bağlama duyarlı sözdizimi
- Çalışma zamanındaki tiplere göre metot seçimi ve değişebilen metaclass'lar
- Closure'larda `owner`, `delegate` ve çözümleme stratejisi
- GDK'nın büyüklüğü: beş ana sınıfta yaklaşık 2.170 public static metot
- Çıktıda görünen JDK davranışları: `HashMap` sırası, `BigDecimal` ölçeği,
  `Double.toString`, `hashCode`

## Mimari kararlar

1. Önce ağaç yorumlayıcı; bytecode kararı ölçüme bağlı
2. Elle yazılmış lexer ve parser
3. Java tiplerini koruyan değer modeli
4. Tanıtıcı tabanlı mark-sweep çöp toplayıcı
5. Metaclass sürümüne bağlı çağrı noktası önbelleği
6. Desteklenmeyen özellikler için açık hata
7. Başlangıçta tek iş parçacığı

## Performans beklentisi

Planlama sırasında tek satırlık bir betik Groovy'de 0,8–1,1 saniye sürdü; asıl
kazanç başlangıç süresinde beklenir. Uzun hesaplamalarda ısınmış JVM'nin
gerisinde kalınacağı kabul edildi.

## Aşamalar

| Aşama | Kapsam |
|---|---|
| 0 | Workspace, CI, lisans, hata altyapısı, test koşucusu |
| 1 | Tipler, operatörler, koşul, döngü, fonksiyon, string, GC |
| 2 | Liste, map, range, closure, regex, GDK, REPL |
| 3 | Sınıflar, nesne modeli, istisnalar |
| 4 | Dinamik özellikler, trait, yaygın dönüşümler |
| 5 | JSON, dosya, tarih, biçimlendirme |
| 6 | Profil; gerekirse bytecode ve VM |
| 7 | İsteğe bağlı JVM köprüsü |

Aşama 2 sonunda durum yeniden değerlendirilir: groovyrs'e göre gerçek bir
üstünlük yoksa hedef daraltılır.

## Riskler

| Risk | Önlem |
|---|---|
| GDK/JDK yüzeyinin bitmemesi | Gerçek kullanım sıklığına göre öncelik |
| Sessiz davranış farkı | Orijinal Groovy ile karşılaştırma ve fuzzing |
| GC'de kaçan kök | Her güvenli noktada toplama yapan stres modu |
| Groovy'nin değişmesi | Hedefi 6.0.1'e sabitlemek |
| Kapsam kayması | Her aşamada yazılı "yapılmayacaklar" listesi |

## Lisans ve isim

Lisans Apache-2.0. `rustgroovy` yalnızca çalışma adı; yayından önce bağımsız bir
isim seçilecek.
