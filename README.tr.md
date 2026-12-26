# PathRescue

[English](README.md) · **Türkçe**

Bir proje klasörünü taşıyor veya yeniden adlandırıyorsun. Claude Code oturumları artık listelemiyor, Codex eski konumu açıyor, VS Code ölü bir kayıt gösteriyor, masaüstündeki kısayol çalışmıyor. PathRescue bu bozuk başvuruları bulur, dosyaların nereye gittiğini belirler ve her değişikliği onaylamanın ardından onarır.

Windows 10/11 için bir masaüstü uygulamasıdır. Yerel çalışır: hesap, bulut servisi ve telemetri yoktur.

![Türkçe arayüzde genel bakış](docs/images/overview-dark-tr.png)

## Kurulum

[Releases](https://github.com/hibnaa/PathRescue/releases) sayfasından indir:

- `…_x64-setup.exe` yalnızca geçerli kullanıcı için kurar, yönetici yetkisi istemez.
- `…_x64-portable.zip` herhangi bir klasörden çalışır, komut satırı aracını da içerir.

Projenin sertifikası olmadığı için dosyalar **kod imzalı değildir**. SmartScreen bilinmeyen yayıncı uyarısı verebilir. Her sürümde SHA-256 değerleri bulunur; dosyanın bu depodan derlendiğini `gh attestation verify <dosya> --repo hibnaa/PathRescue` ile doğrulayabilirsin.

## Kullanım

1. Projelerinin ve dosyalarının durduğu klasörleri seç. PathRescue bunların yerel bir dizinini oluşturur.
2. Tarama yap. Tarama hiçbir şeyi değiştirmez.
3. **Bozuk bağlantılar** bölümünde önerilen konumlara ve gerekçelerine bak. Doğru olanı onayla veya konumu kendin seç.
4. **Onarım önizlemesinde** bütün değişiklikleri denetle, sonra onar.
5. Vazgeçersen **Onarımlar ve yedekler** bölümünden özgün dosyaları geri yükle.

PathRescue en güvenilir sonucu, klasörü bir şey taşınmadan *önce* dizine almışsa verir. Sonradan da yardımcı olur ama kanıtlar daha zayıftır.

## Neleri onarır

| Uygulama | Başvurular | Doğrulanan sürüm |
| --- | --- | --- |
| Claude Code | Oturum klasörleri, oturum günlükleri, proje ayarları, istem geçmişi | 2.1.358 |
| Codex CLI | Oturum günlükleri, oturum veritabanı, güvenilen projeler | 0.180.0 |
| Visual Studio Code | Son açılanlar, çalışma alanı durumu, profil eşlemeleri, `.code-workspace` dosyaları | 1.151.1 |
| Windows kısayolları | Masaüstü, Başlat menüsü ve görev çubuğunda hedef, çalışma klasörü, simge | Windows 11 |
| JSON, YAML, TOML, INI, XML | Tamamı bir yol olan değerler. Sen izin verene kadar yalnızca bildirir | yok |

Başka uygulamalar [adapter dosyalarıyla](docs/ADAPTERS.md) eklenebilir. Bunlar yalnızca veridir, kod çalıştıramaz.

## Nasıl karar verir

Ad benzerliği tek başına yetmez. PathRescue; Windows dosya kimliği, kayıtlı taşımalar, içerik, boyut, zamanlar, klasör içeriği ve Git uzak deposu gibi bilgileri karşılaştırır, hangilerinin örtüştüğünü ve çeliştiğini gösterir.

| Seviye | Anlamı |
| --- | --- |
| Doğrulandı | Dosya kimliği, kayıtlı bir taşıma veya aynı içerik kimliği kanıtlıyor |
| Güçlü | Birbirinden bağımsız birkaç bilgi örtüşüyor, çelişen yok |
| Olası | Bazı bilgiler örtüşüyor; kendin de denetle |
| Zayıf | Benzer bir addan fazlası yok |

Bunlar olasılık değil, kuraldır. Toplu onay yalnızca doğrulanmış ve tek anlamlı eşleşmeler için kullanılabilir.

## Güvenlik

- Her eski ve yeni değeri gösteren planı onaylamadan hiçbir şey yazılmaz.
- Dosyalar önce yedeklenir, yazmadan hemen önce yeniden denetlenir, atomik olarak değiştirilir ve ardından doğrulanır. Metin dosyalarında yalnızca yolun kendisi değişir.
- Bir sorun çıkarsa o onarımın dosyaları geri yüklenir. Çökme veya elektrik kesintisiyle yarıda kalan onarım bir sonraki açılışta fark edilir.
- Kullanımdaki dosyalara zorla müdahale edilmez. Onarımın üzerine yazabilecek uygulamaların önce kapatılması gerekir.

Windows birden çok dosyayı tek ve bölünmez bir adımda değiştiremez. Onarım sırasında kısa bir süre bazı dosyalar yeni, bazıları eskidir. Neyin güvence altında olduğunu [güvenlik ve veri bütünlüğü denetimi](docs/SECURITY-AUDIT.md) anlatır (İngilizce).

## Bilinen sınırlamalar

- Başka sürücüye taşıma, kopyalayıp silmektir. Kopyanın kimliği yenidir; PathRescue dosyanın içeriğini önceden kaydetmediyse taşımayı yalnızca çıkarımla bulur.
- Dizine alınan klasörlerin dışındaki dosyalar bulunamaz.
- Konuşma metinleri değiştirilmez. Oturumlarda geçen eski yollar olduğu gibi kalır.
- Codex masaüstü uygulamasının verilerine dokunulmaz, yalnızca CLI desteklenir.
- Salt okunur dosyalar, birden çok sabit bağlantısı olan dosyalar ve bağlantıların kendileri düzenlenmez. Ortak Başlat menüsü kısayolları yönetici yetkisi gerektirir, PathRescue bunu istemez.
- Claude Code çok uzun yollarda oturum klasörünün adını kısaltır. PathRescue bu kadar uzun yollara onarım yapmaz.
- Uygulamalar veri biçimlerini değiştirebilir. PathRescue tanımadığı düzenlere dokunmaz.

Performans ölçümleri [docs/BENCHMARKS.md](docs/BENCHMARKS.md), geliştirme bilgileri [CONTRIBUTING.md](CONTRIBUTING.md) dosyasındadır.

## Lisans

[MIT](LICENSE)

PathRescue bağımsız bir projedir; Anthropic, OpenAI veya Microsoft ile bağlantısı yoktur.
