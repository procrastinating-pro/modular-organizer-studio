![Modular Organizer Studio](docs/screenshot.png)
# Modular Organizer Studio

Parametryczny generator modułowych organizerów pod druk FDM 3D. Aplikacja desktopowa w Rust
(eframe/egui + OpenGL) w stylu „Industrial Dark Mode”.

## Uruchomienie

```bash
cargo run --release
```

## Moduły

- **01 Pojemnik**: wymiary w modułach siatki, ścianki, dno, przegrody (liczba i wysokość),
  stopki samocentrujące oraz warga do piętrowania.
- **02 Płyta bazowa**: gniazda pasujące do stopek pojemników, opcjonalnie bez dna (otwarta rama).
- **03 Pokrywa-siatka**: od spodu stopki jak pojemnik, na górze gniazda jak płyta bazowa.

## Piętrowanie mieszanych rozmiarów

Warga dużego pojemnika przyjmie pojemnik tego samego rozmiaru albo kilka mniejszych w jednym
rzędzie (np. dwa 1×1 na 2×1). Przy dowolnym układzie (np. cztery 1×1 na 2×2 albo 1×1 w środku
3×3) mniejsze pojemniki nie miałyby podparcia od środka. Wtedy połóż na dużym pojemniku
**POKRYWĘ-SIATKĘ** tego samego rozmiaru. Każdy moduł dostaje własne gniazdo, więc na górze
stanie dowolna kombinacja.

Pasowanie: stopka ma w gnieździe i w wardze luz ±0,25 mm na stronę (LUZ GNIAZDA), a między
pojemnikami jest 0,5 mm (LUZ SIATKI). Luz nie sumuje się przy wielu modułach, bo każdy moduł
jest pozycjonowany osobno. Test `mixed_sizes_fit_without_squeezing` sprawdza brak kolizji
pojemników 1×1, 2×1, 1×2 i 2×2 na pokrywie, wardze i płycie, także po przesunięciu o cały luz.
Kontrola FDM ostrzega, gdy luz jest za mały dla wybranego materiału (PLA 0,20, ABS/ASA 0,25,
PETG 0,30, TPU 0,35 mm).

## Pod druk FDM

- Fazowania stopek, gniazd i wargi są budowane jako schodki o wysokości warstwy. Po pocięciu
  slicer daje gładki skos, a geometria jest wyrównana do warstw.
- Przycisk **DOPASUJ DO DYSZY I WARSTWY** zaokrągla grubość ścianek do pełnej liczby obrysów
  (model ekstruzji jak w PrusaSlicer/Orca), a wysokości do wielokrotności warstwy.
- Panel **KONTROLA FDM** sprawdza: czy model mieści się na stole, szczelność siatki, kąty
  nawisów, liczbę obrysów, liczbę warstw dna, szerokość wargi i żeber oraz luzy.
- Raport podaje masę, długość filamentu, koszt i orientacyjny czas druku.
- Eksport do binarnego STL (mm, Z w górę). Siatka jest zawsze szczelna (manifold), również
  z zaokrągleniem, co sprawdzają testy (`cargo test`).

## Wymiary zewnętrzne

Sekcja **Z1 WYMIARY ZEWNĘTRZNE** pokazuje w dużych okienkach obrys X × Y i wysokość Z. Pod
nimi są: liczba modułów, wysokość korpusu, wysokość wargi, skok piętra (o ile rośnie stos z
każdym kolejnym pojemnikiem), promień narożników oraz zajętość stołu (procent powierzchni i
ile sztuk zmieści się w jednym wydruku przy odstępie 5 mm).

## Wymiary wewnętrzne

Sekcja **W1 WYMIARY WEWNĘTRZNE** w raporcie pokazuje:
- światło komory (X × Y) i głębokość od dna do krawędzi ścianki,
- całe wnętrze bez przegródek, wysokość przegródek nad dnem i promień narożnika wewnętrznego,
- zwężenie otworu u góry przez podparcie wargi (ile mm na stronę i od jakiej wysokości),
- pojemność komory i całego wnętrza w ml.

W podglądzie 3D (przycisk WYMIARY) na środku dna jest jedna tabliczka KOMORA. Wartości są
jedna pod drugą: `x =` szerokość komory i liczba komór wzdłuż X, `y =` to samo wzdłuż Y,
`z =` głębokość.

Wszystkie wymiary są w kolorach kierunków, takich samych jak osie na stole w podglądzie:
**X czerwony, Y zielony, Z (wysokość/głębokość) niebieski**. Dotyczy to tabliczki komory, wymiarów zewnętrznych, raportu i nazw parametrów (np. MODUŁY X). Pojemność
trafia do bazy CSV jako kolumna `pojemnosc_ml`.

## Zaokrąglenie narożników

Parametr **ZAOKRĄGLENIE** (sekcja S1) to promień zewnętrznych narożników pojemnika. Ścianki,
stopki i warga dostają promienie współśrodkowe, więc grubość ścianki zostaje stała. Płyta
bazowa dostaje promień R + margines + luz/2, a jej narożne gniazdo pasuje do zaokrąglonej
stopki. Wartość 0 daje ostre narożniki.

## Baza projektów (CSV)

**ZAPISZ** otwiera okno, w którym podajesz nazwę (do czego jest organizer). Projekt trafia jako
nowy wiersz do pliku `organizer_baza.csv` w folderze, z którego uruchomiono program.
Pierwsze kolumny służą do rozpoznania projektu:

`id, nazwa, modul, raster_mm, wymiary_mm, moduly, komory, komora_mm, pojemnosc_ml, zaokraglenie_mm, masa_g, czas_druku, material, zapisano`

Za nimi są wszystkie parametry (np. `bin.wall`, `system.corner_radius`), z których projekt
jest odtwarzany. **OTWÓRZ** pokazuje listę zapisów z nazwą, rasterem i danymi
rozpoznawczymi. Raster jest podświetlony na pomarańczowo, gdy różni się od bieżącego projektu
(takie elementy do siebie nie pasują). Każdy zapis można wczytać albo usunąć. Brakujące kolumny dostają wartości domyślne.
