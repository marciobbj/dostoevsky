//! Built-in demo book project so a new writer can explore projects, parts, alternatives, cuts,
//! comments, notes, the Characters studio, and the Pages & Preview proof table in one click.

use std::io;
use std::path::{Path, PathBuf};

use export::{FrontPage, Paper, Style};
use gpui_kit::App;
use l10n::Lang;

use crate::characters::{CharacterBook, CharacterTrait, Importance, SWATCHES};
use crate::files;
use crate::pages::PageSetup;
use crate::prefs::Prefs;
use crate::project::{self, Kind, Settings};

struct DemoCopy {
    folder: &'static str,
    title: &'static str,
    subtitle: &'static str,
    author: &'static str,
    byline: &'static str,
    toc_title: &'static str,
    dedication: &'static str,
    epigraph: &'static str,
    epigraph_author: &'static str,
    part1_dir: &'static str,
    part2_dir: &'static str,
    chapters: &'static [(&'static str, &'static str, &'static str)], // (subdir, filename, welcome-markup)
    notes: &'static [(&'static str, &'static str)],                // (filename, markdown)
    cuts_md: &'static str,
}

const LOREM_A: &str = "Lorem ipsum dolor sit amet, consectetur adipiscing elit. Sed non risus. Suspendisse lectus tortor, dignissim sit amet, adipiscing nec, ultricies sed, dolor. Cras elementum ultrices diam. Maecenas ligula massa, varius a, semper congue, euismod non, mi. Proin porttitor, orci nec nonummy molestie, enim est eleifend mi, non fermentum diam nisl sit amet erat.";

const LOREM_B: &str = "Duis semper. Duis arcu massa, scelerisque vitae, consequat in, pretium a, enim. Pellentesque congue. Ut in risus volutpat libero pharetra tempor. Cras vestibulum bibendum augue. Praesent egestas leo in pede. Praesent blandit odio eu enim. Pellentesque sed dui ut augue blandit sodales. Vestibulum ante ipsum primis in faucibus orci luctus et ultrices posuere cubilia Curae; Aliquam nibh.";

const LOREM_C: &str = "Mauris ac mauris sed pede pellentesque fermentum. Maecenas adipiscing ante non diam sodales hendrerit. Ut velit mauris, egestas sed, gravida nec, ornare ut, mi. Aenean ut orci vel massa suscipit pulvinar. Nulla sollicitudin. Fusce varius, ligula non tempus aliquam, nunc turpis ullamcorper nibh, in tempus sapien eros vitae ligula.";

fn pt_br_copy() -> DemoCopy {
    DemoCopy {
        folder: "A Ponte de Vidro (Demo)",
        title: "A Ponte de Vidro",
        subtitle: "Crônicas de uma cidade à margem da névoa",
        author: "Helena Duarte",
        byline: "Edição de demonstração · Dostoevsky",
        toc_title: "Sumário",
        dedication: "Para todos os que guardam uma frase na gaveta antes de deixá-la partir.",
        epigraph: "“Toda cidade que se mira nas águas acaba descobrindo duas versões da mesma margem.”",
        epigraph_author: "Cadernos de Clara Viana",
        part1_dir: "parte-1-alvorada",
        part2_dir: "parte-2-travessia",
        chapters: &[
            (
                "parte-1-alvorada",
                "01-prefacio.md",
                "# Prefácio\n\n\
                 Este projeto de demonstração reúne os principais recursos do Dostoevsky: capítulos em partes, {{alternativas|variações|rascunhos}} no próprio texto, [[recortes preservados e comentários na margem :: Este é um comentário de exemplo. Alterne para o modo Edição para ver marcações, alternativas e notas na margem.]], elenco de personagens e pré-visualização de páginas.\n\n\
                 ~~Este parágrafo foi recortado com Ctrl+X — ele permanece esmaecido no lugar sem entrar na contagem final nem na exportação.~~\n\n\
                 Clara Viana abriu o mapa sobre a mesa de cedro antes que o sino de Mateus Salles anunciasse o amanhecer. Na margem leste, onde o rio se estreitava sob a ponte de vidro, o silêncio parecia {{antigo|espesso|inevitável}}.\n\n\
                 > O que você escreve em um projeto fica salvo em arquivos Markdown simples, organizados por pastas.\n",
            ),
            (
                "parte-1-alvorada",
                "02-a-chegada.md",
                "# A Chegada\n\n\
                 Clara Viana desceu as escadas de pedra carregando o estojo de compassos. Mateus Salles já a esperava junto ao primeiro arco, observando a bruma subir devagar. [[A cidade inteira parecia suspensa entre dois relógios. :: Experimente selecionar uma frase e criar novas alternativas com Ctrl+Shift+A.]]\n\n\
                 <<Este trecho foi recortado sem rastro e espera no painel Recortes para ser reaproveitado em qualquer capítulo.>>\n\n\
                 Lorem ipsum dolor sit amet, consectetur adipiscing elit. Clara Viana caminhou pela galeria coberta enquanto Dona Beatriz organizava os volumes raros da biblioteca ribeirinha. Sed non risus; suspendisse lectus tortor, dignissim sit amet, adipiscing nec, ultricies sed, dolor.\n\n\
                 ---\n\n\
                 Duis semper. Mateus Salles ajustou o pêndulo de latão e anotou a hora exata no caderno. Pellentesque congue, ut in risus volutpat libero pharetra tempor. Cras vestibulum bibendum augue, praesent egestas leo in pede.\n",
            ),
            (
                "parte-1-alvorada",
                "03-o-bairro-das-lanternas.md",
                "# O Bairro das Lanternas\n\n\
                 Ao entardecer, Tomás acendia os lampiões do cais enquanto a barca balançava presa às argolas de ferro. Dona Beatriz dizia que ninguém conhecia melhor as marés do que o barqueiro, embora ele nunca atravessasse o rio depois do crepúsculo.\n\n\
                 Lorem ipsum dolor sit amet, consectetur adipiscing elit. Sed non risus. Suspendisse lectus tortor, dignissim sit amet, adipiscing nec, ultricies sed, dolor. Cras elementum ultrices diam. Maecenas ligula massa, varius a, semper congue, euismod non, mi.\n\n\
                 Duis semper. Duis arcu massa, scelerisque vitae, consequat in, pretium a, enim. Clara Viana comparou suas anotações antigas com o desenho das ruas estreitas. Pellentesque congue. Ut in risus volutpat libero pharetra tempor. Cras vestibulum bibendum augue.\n\n\
                 Mauris ac mauris sed pede pellentesque fermentum. Maecenas adipiscing ante non diam sodales hendrerit. Ut velit mauris, egestas sed, gravida nec, ornare ut, mi. Aenean ut orci vel massa suscipit pulvinar.\n",
            ),
            (
                "parte-2-travessia",
                "01-cartas-na-chuva.md",
                "# Cartas na Chuva\n\n\
                 A carta de Dona Beatriz chegou num envelope {{úmido|dobrado|amarelado}} pelo sereno. Dentro dela havia apenas um esboço da ponte e três datas riscadas a lápis.\n\n\
                 > “Nem todo caminho perdido desaparece do mapa; alguns apenas mudam de estação.”\n\n\
                 Mateus Salles releu o bilhete duas vezes antes de chamar Clara Viana. Lorem ipsum dolor sit amet, consectetur adipiscing elit. Sed non risus. Suspendisse lectus tortor, dignissim sit amet, adipiscing nec, ultricies sed, dolor. Cras elementum ultrices diam.\n\n\
                 Duis semper. Duis arcu massa, scelerisque vitae, consequat in, pretium a, enim. Tomás aguardava no pier com a lanterna apagada. Pellentesque congue. Ut in risus volutpat libero pharetra tempor. Cras vestibulum bibendum augue. Praesent egestas leo in pede.\n",
            ),
            (
                "parte-2-travessia",
                "02-a-travessia.md",
                "# A Travessia\n\n\
                 Quando o primeiro raio de sol tocou os arcos de vidro, Clara Viana e Mateus Salles deram o primeiro passo sobre a ponte. O som dos passos ecoava claro contra o murmúrio da água lá embaixo.\n\n\
                 Lorem ipsum dolor sit amet, consectetur adipiscing elit. Sed non risus. Suspendisse lectus tortor, dignissim sit amet, adipiscing nec, ultricies sed, dolor. Cras elementum ultrices diam. Maecenas ligula massa, varius a, semper congue, euismod non, mi. Proin porttitor, orci nec nonummy molestie, enim est eleifend mi.\n\n\
                 Mauris ac mauris sed pede pellentesque fermentum. Dona Beatriz observava da janela alta da biblioteca, enquanto Tomás soltava finalmente a amarra da barca. Maecenas adipiscing ante non diam sodales hendrerit. Ut velit mauris, egestas sed, gravida nec, ornare ut, mi.\n",
            ),
            (
                "parte-2-travessia",
                "03-epilogo.md",
                "# Epílogo\n\n\
                 Na manhã seguinte, o mapa de Clara Viana estava completo — exceto por uma pequena margem em branco deixada de propósito no canto sul. Mateus Salles sorriu ao vê-la e guardou a chave do campanário no bolso.\n\n\
                 Duis semper. Duis arcu massa, scelerisque vitae, consequat in, pretium a, enim. Pellentesque congue. Ut in risus volutpat libero pharetra tempor. Cras vestibulum bibendum augue.\n",
            ),
        ],
        notes: &[
            (
                "cronologia.md",
                "# Cronologia & Notas\n\n\
                 Esta pasta **notes/** fica fora da contagem de palavras e da exportação do livro.\n\n\
                 - **Dia 1:** Clara Viana chega ao cais com o mapa incompleto.\n\
                 - **Dia 2:** Encontro com Mateus Salles na torre do relógio.\n\
                 - **Dia 3:** Dona Beatriz entrega a carta guardada no arquivo.\n\
                 - **Dia 4:** A travessia ao amanhecer.\n",
            ),
            (
                "ideias-soltas.md",
                "# Ideias soltas\n\n\
                 - Explorar o contraste entre o som dos sinos e o silêncio da névoa.\n\
                 - Conferir no menu **Personagens** (`Ctrl+Shift+B`) as fichas de Clara, Mateus, Beatriz e Tomás.\n\
                 - Abrir **Páginas e visualização** (`Ctrl+Shift+L`) para ver a Folha de Rosto, Sumário, Dedicatória, Epígrafe e capítulos em grade.\n",
            ),
        ],
        cuts_md: "<!-- dostoevsky v1 -->\n\n\
                  A chuva tamborilava nos telhados de ardósia enquanto o relógio da praça batia duas horas.\n\n\
                  Talvez a ponte nunca tivesse sido construída para ligar duas margens, mas para guardar a memória de quem hesita.\n",
    }
}

fn en_copy() -> DemoCopy {
    DemoCopy {
        folder: "The Glass Bridge (Demo)",
        title: "The Glass Bridge",
        subtitle: "Chronicles of a city at the edge of the mist",
        author: "Helena Duarte",
        byline: "Demo edition · Dostoevsky",
        toc_title: "Contents",
        dedication: "For everyone who keeps a sentence in the drawer before letting it go.",
        epigraph: "“Every city that looks into the river eventually discovers two versions of the same shore.”",
        epigraph_author: "Clara Viana’s Notebooks",
        part1_dir: "part-1-dawn",
        part2_dir: "part-2-crossing",
        chapters: &[
            (
                "part-1-dawn",
                "01-preface.md",
                "# Preface\n\n\
                 This demo project brings together Dostoevsky’s core features: chapters in parts, inline {{alternatives|variations|drafts}}, [[preserved cuts and margin comments :: This is a sample comment. Switch to Editing mode to explore underlines, alternatives, and margin notes.]], a character cast, and the live Pages & Preview proof table.\n\n\
                 ~~This paragraph was cut with Ctrl+X — it stays faded in place without entering your word count or final export.~~\n\n\
                 Clara Viana unrolled the map across the cedar table before Mateus Salles’s tower bell announced dawn. Along the east bank, where the river narrowed under the glass bridge, the silence felt {{ancient|thick|inevitable}}.\n\n\
                 > Everything in a project lives in plain Markdown files organized by folders.\n",
            ),
            (
                "part-1-dawn",
                "02-the-arrival.md",
                "# The Arrival\n\n\
                 Clara Viana climbed down the stone steps carrying her brass compass case. Mateus Salles was already waiting beside the first arch, watching the mist rise slowly. [[The whole city seemed suspended between two clocks. :: Try selecting any phrase and adding alternatives with Ctrl+Shift+A.]]\n\n\
                 <<This line was cut without a trace and waits in the Cuts panel ready to drop into any chapter.>>\n\n\
                 Lorem ipsum dolor sit amet, consectetur adipiscing elit. Clara Viana walked beneath the covered arcade while Dona Beatriz sorted the rare folios of the riverside library. Sed non risus; suspendisse lectus tortor, dignissim sit amet, adipiscing nec, ultricies sed, dolor.\n\n\
                 ---\n\n\
                 Duis semper. Mateus Salles adjusted the brass pendulum and noted the exact hour in his ledger. Pellentesque congue, ut in risus volutpat libero pharetra tempor. Cras vestibulum bibendum augue, praesent egestas leo in pede.\n",
            ),
            (
                "part-1-dawn",
                "03-the-lantern-district.md",
                "# The Lantern District\n\n\
                 At dusk, Tomás lit the harbour lamps while the ferry rocked gently against its iron rings. Dona Beatriz used to say no one knew the tides better than the ferryman, though he never crossed after sunset.\n\n\
                 Lorem ipsum dolor sit amet, consectetur adipiscing elit. Sed non risus. Suspendisse lectus tortor, dignissim sit amet, adipiscing nec, ultricies sed, dolor. Cras elementum ultrices diam. Maecenas ligula massa, varius a, semper congue, euismod non, mi.\n\n\
                 Duis semper. Duis arcu massa, scelerisque vitae, consequat in, pretium a, enim. Clara Viana compared her older sketches against the winding streets. Pellentesque congue. Ut in risus volutpat libero pharetra tempor. Cras vestibulum bibendum augue.\n\n\
                 Mauris ac mauris sed pede pellentesque fermentum. Maecenas adipiscing ante non diam sodales hendrerit. Ut velit mauris, egestas sed, gravida nec, ornare ut, mi. Aenean ut orci vel massa suscipit pulvinar.\n",
            ),
            (
                "part-2-crossing",
                "01-letters-in-the-rain.md",
                "# Letters in the Rain\n\n\
                 Dona Beatriz’s letter arrived in an envelope {{damp|creased|yellowed}} from the evening mist. Inside lay a rough sketch of the bridge and three dates underlined in pencil.\n\n\
                 > “Not every lost road vanishes from the map; some merely change seasons.”\n\n\
                 Mateus Salles read the note twice before calling Clara Viana. Lorem ipsum dolor sit amet, consectetur adipiscing elit. Sed non risus. Suspendisse lectus tortor, dignissim sit amet, adipiscing nec, ultricies sed, dolor. Cras elementum ultrices diam.\n\n\
                 Duis semper. Duis arcu massa, scelerisque vitae, consequat in, pretium a, enim. Tomás waited on the pier with his lantern unlit. Pellentesque congue. Ut in risus volutpat libero pharetra tempor. Cras vestibulum bibendum augue. Praesent egestas leo in pede.\n",
            ),
            (
                "part-2-crossing",
                "02-the-crossing.md",
                "# The Crossing\n\n\
                 When the first shaft of sunlight struck the glass arches, Clara Viana and Mateus Salles took their first step onto the bridge. Their footsteps echoed crisp above the murmur of the river below.\n\n\
                 Lorem ipsum dolor sit amet, consectetur adipiscing elit. Sed non risus. Suspendisse lectus tortor, dignissim sit amet, adipiscing nec, ultricies sed, dolor. Cras elementum ultrices diam. Maecenas ligula massa, varius a, semper congue, euismod non, mi. Proin porttitor, orci nec nonummy molestie, enim est eleifend mi.\n\n\
                 Mauris ac mauris sed pede pellentesque fermentum. Dona Beatriz watched from the high library window as Tomás finally cast off the ferry line. Maecenas adipiscing ante non diam sodales hendrerit. Ut velit mauris, egestas sed, gravida nec, ornare ut, mi.\n",
            ),
            (
                "part-2-crossing",
                "03-epilogue.md",
                "# Epilogue\n\n\
                 The next morning Clara Viana’s map was complete—save for a small blank margin left deliberately in the southern corner. Mateus Salles smiled when he saw it and slipped the bell-tower key into his coat pocket.\n\n\
                 Duis semper. Duis arcu massa, scelerisque vitae, consequat in, pretium a, enim. Pellentesque congue. Ut in risus volutpat libero pharetra tempor. Cras vestibulum bibendum augue.\n",
            ),
        ],
        notes: &[
            (
                "timeline.md",
                "# Timeline & Notes\n\n\
                 Files inside **notes/** stay outside word counts and final book exports.\n\n\
                 - **Day 1:** Clara Viana arrives at the pier with an unfinished map.\n\
                 - **Day 2:** Meeting with Mateus Salles at the clock tower.\n\
                 - **Day 3:** Dona Beatriz shares the letter from the archive.\n\
                 - **Day 4:** The crossing at dawn.\n",
            ),
            (
                "ideas.md",
                "# Loose Ideas\n\n\
                 - Contrast the sound of the brass bells with the hush of the river fog.\n\
                 - Open **Characters** (`Ctrl+Shift+B` / `⇧⌘B`) to inspect Clara, Mateus, Beatriz, and Tomás.\n\
                 - Open **Pages & Preview** (`Ctrl+Shift+L` / `⇧⌘L`) to inspect the Title Page, Table of Contents, Dedication, Epigraph, and multi-page proof grid.\n",
            ),
        ],
        cuts_md: "<!-- dostoevsky v1 -->\n\n\
                  Rain drummed on the slate roofs while the square’s clock struck two.\n\n\
                  Perhaps the bridge was never built to join two shores, only to keep the memory of those who hesitate.\n",
    }
}

type CharSpec = (&'static str, &'static str, Importance, u32, &'static str, &'static str, &'static str, &'static str, &'static str, &'static [(&'static str, &'static str)], &'static str);

fn demo_characters(pt: bool) -> CharacterBook {
    let mut book = CharacterBook::default();
    let specs: [CharSpec; 4] = if pt {
        [
            (
                "Clara Viana",
                "Cartógrafa · Protagonista",
                Importance::Main,
                SWATCHES[0],
                "Uma cartógrafa meticulosa decidida a mapear uma cidade que muda de forma sob a névoa.",
                "Encontrar ordem e sentido em memórias fragmentadas.",
                "Completar o mapa da ponte antes do solstício.",
                "Os próprios lugares se transformam cada vez que ela tenta fixá-los no papel.",
                "Descobre que um bom mapa deixa espaço para o desconhecido.",
                &[("Idade", "29"), ("Traço marcante", "Carrega sempre um estojo de compassos de latão"), ("Voz", "Precisa, calma, cheia de pausas")],
                "Cresceu na margem norte observando os arcos da ponte através da janela do estúdio do avô.",
            ),
            (
                "Mateus Salles",
                "Relojoeiro · Co-protagonista",
                Importance::Main,
                SWATCHES[2],
                "O guardião silencioso dos sinos e relógios da torre ribeirinha.",
                "Preservar o compasso da cidade contra o esquecimento.",
                "Fazer o grande sino voltar a soar no alvorecer da travessia.",
                "Desconfia de mudanças bruscas e teme perder o equilíbrio que mantém há anos.",
                "Percebe que o tempo não serve para prender o passado, mas para abrir passagem.",
                &[("Idade", "34"), ("Ocupação", "Relojoeiro da torre"), ("Qualidades", "Paciente e observador")],
                "Conhece cada engrenagem do campanário de cor e anota a hora de todas as marés.",
            ),
            (
                "Dona Beatriz",
                "Arquivista · Mentora",
                Importance::Secondary,
                SWATCHES[4],
                "A guardiã bem-humorada da biblioteca ribeirinha e de cartas antigas.",
                "Manter vivas as histórias que ninguém mais lembra de procurar.",
                "Entregar a carta certa no momento em que Clara estiver pronta.",
                "O arquivo sofre com a umidade do rio e a pressa dos tempos novos.",
                "Confia o legado do arquivo à nova geração.",
                &[("Idade", "68"), ("Personalidade", "Acolhedora e perspicaz")],
                "Guarda uma coleção de mapas antigos desenhados por viajantes do século passado.",
            ),
            (
                "Tomás",
                "Barqueiro",
                Importance::Minor,
                SWATCHES[1],
                "O barqueiro que conhece todas as correntes, mas nunca cruza o rio após o crepúsculo.",
                "Proteger seus passageiros respeitando os sinais da água.",
                "Manter o cais iluminado durante os meses de névoa.",
                "Lembra de uma travessia perdida décadas atrás.",
                "Solta a amarra ao amanhecer quando a ponte volta a brilhar.",
                &[("Ocupação", "Barqueiro do cais")],
                "Fala pouco, mas suas frases curtas quase sempre antecipam a mudança do tempo.",
            ),
        ]
    } else {
        [
            (
                "Clara Viana",
                "Cartographer · Protagonist",
                Importance::Main,
                SWATCHES[0],
                "A meticulous cartographer determined to map a city that shifts beneath the river mist.",
                "Find clarity and order inside fragmented memories.",
                "Finish mapping the glass bridge before the solstice.",
                "The streets themselves seem to change whenever she tries to pin them down.",
                "Realizes that a living map must leave room for the unknown.",
                &[("Age", "29"), ("Signature item", "A worn brass compass case"), ("Voice", "Measured, calm, attentive")],
                "Grew up on the north bank sketching the bridge arches from her grandfather’s studio.",
            ),
            (
                "Mateus Salles",
                "Watchmaker · Co-protagonist",
                Importance::Main,
                SWATCHES[2],
                "The quiet keeper of the riverside clock tower and its silent bells.",
                "Preserve the city’s rhythm against forgetting.",
                "Ring the great bell again at dawn on the morning of the crossing.",
                "Fears that sudden change will break the delicate balance he has guarded for years.",
                "Learns that time is meant to open a passage, not lock the past in place.",
                &[("Age", "34"), ("Occupation", "Clock-tower watchmaker"), ("Strengths", "Patient, observant")],
                "Knows every gear in the belfry by touch and logs every tide in a pocket ledger.",
            ),
            (
                "Dona Beatriz",
                "Archivist · Mentor",
                Importance::Secondary,
                SWATCHES[4],
                "The sharp-witted guardian of the riverside library and its forgotten letters.",
                "Keep alive the stories no one remembers to look for.",
                "Place the right letter in Clara’s hands when she is ready to read it.",
                "River damp and modern haste threaten the old archive.",
                "Entrusts the archive’s legacy to a new generation.",
                &[("Age", "68"), ("Personality", "Warm, incisive")],
                "Keeps a cabinet of hand-drawn maps left behind by travellers a century ago.",
            ),
            (
                "Tomás",
                "Ferryman",
                Importance::Minor,
                SWATCHES[1],
                "A ferryman who reads every current yet never crosses after sunset.",
                "Keep his passengers safe by respecting the river’s warnings.",
                "Keep the pier lanterns burning through the foggy season.",
                "Remembers a crossing lost to the mist decades ago.",
                "Finally casts off at sunrise when light returns to the arches.",
                &[("Occupation", "Pier ferryman")],
                "Speaks rarely, yet his quiet remarks almost always foretell a shift in the weather.",
            ),
        ]
    };

    for (name, role, importance, color, summary_line, motivation, goal, conflict, epiphany, traits, notes) in specs {
        let id = book.add(importance);
        if let Some(c) = book.get_mut(&id) {
            c.name = name.into();
            c.role = role.into();
            c.color = color;
            c.summary_line = summary_line.into();
            c.motivation = motivation.into();
            c.goal = goal.into();
            c.conflict = conflict.into();
            c.epiphany = epiphany.into();
            c.traits = traits
                .iter()
                .map(|(k, v)| CharacterTrait { name: (*k).into(), value: (*v).into() })
                .collect();
            c.notes = notes.into();
        }
    }
    book
}

fn demo_pages_setup(copy: &DemoCopy) -> PageSetup {
    PageSetup {
        style: Style::Book.key().into(),
        paper: Paper::A5.key().into(),
        whole_book: true,
        page_numbers: true,
        file_titles: false,
        title_page: true,
        title: copy.title.into(),
        subtitle: copy.subtitle.into(),
        author: copy.author.into(),
        byline: copy.byline.into(),
        dedication_page: true,
        dedication: copy.dedication.into(),
        epigraph_page: true,
        epigraph: copy.epigraph.into(),
        epigraph_author: copy.epigraph_author.into(),
        toc_page: true,
        toc_title: copy.toc_title.into(),
        front_order: vec![
            FrontPage::TitlePage.key().into(),
            FrontPage::TableOfContents.key().into(),
            FrontPage::Dedication.key().into(),
            FrontPage::Epigraph.key().into(),
        ],
        ..Default::default()
    }
}

/// Materializes the demo book project inside `dir` (overwriting/creating the sample structure).
pub fn write_demo_project(dir: &Path, lang: Lang) -> io::Result<()> {
    let pt = lang == Lang::PtBr;
    let copy = if pt { pt_br_copy() } else { en_copy() };

    std::fs::create_dir_all(dir.join(copy.part1_dir))?;
    std::fs::create_dir_all(dir.join(copy.part2_dir))?;
    std::fs::create_dir_all(dir.join("notes"))?;

    let settings = Settings {
        kind: Kind::Book,
        notes: Some("notes".into()),
        title: Some(copy.title.into()),
        author: Some(copy.author.into()),
        date: None,
        look: Default::default(),
    };
    project::write_settings(dir, &settings)?;

    // Expand chapters with enough Lorem Ipsum paragraphs so multi-page book proofs shine.
    for (i, (sub, name, raw)) in copy.chapters.iter().enumerate() {
        let mut full = (*raw).to_string();
        if (1..=4).contains(&i) {
            full.push('\n');
            full.push_str(LOREM_A);
            full.push_str("\n\n");
            full.push_str(LOREM_B);
            full.push_str("\n\n");
            full.push_str(LOREM_C);
            full.push('\n');
        }
        let doc = crate::welcome::build(&full)
            .map(|(d, _)| d)
            .unwrap_or_else(|_| doc_model::Document::from_text(&full));
        let serialized = doc_format::serialize(&doc, true, &Default::default());
        files::write_atomic(&dir.join(sub).join(name), serialized.as_bytes())?;
    }

    for (name, md) in copy.notes {
        files::write_atomic(&dir.join("notes").join(name), md.as_bytes())?;
    }

    let mut drawer_doc = doc_model::Document::new();
    for (i, line) in copy.cuts_md.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with("<!--")).enumerate() {
        let _ = drawer_doc.add_note(i, line);
    }
    let drawer_text = doc_format::serialize_cuts(&drawer_doc, false, &Default::default(), &[]);
    files::write_atomic(&project::drawer_path(dir), drawer_text.as_bytes())?;
    demo_characters(pt).save(&project::characters_path(dir))?;
    demo_pages_setup(&copy).save(&project::pages_path(dir))?;
    Ok(())
}

/// Path of the demo project folder for `lang` under the app's support directory.
pub fn demo_dir(lang: Lang) -> Option<PathBuf> {
    let copy = if lang == Lang::PtBr { pt_br_copy() } else { en_copy() };
    Some(files::support_dir()?.join("Demo").join(copy.folder))
}

/// Ensures the demo project exists on disk and opens it in a project window.
pub fn open(cx: &mut App) {
    let lang = Prefs::get(cx).ui_language();
    let Some(dir) = demo_dir(lang) else { return };
    if !dir.join(project::SETTINGS_FILE).exists() {
        if let Err(e) = write_demo_project(&dir, lang) {
            eprintln!("dostoevsky: could not create demo project: {e}");
            return;
        }
    }
    crate::open_path(dir, cx);
}

#[cfg(test)]
mod tests {
    use super::{demo_pages_setup, pt_br_copy, write_demo_project};
    use crate::characters::CharacterBook;
    use crate::pages::PageSetup;
    use crate::project::{self, Kind};
    use l10n::Lang;

    #[test]
    fn demo_project_creates_valid_book_characters_and_pages_in_pt_and_en() {
        for lang in [Lang::En, Lang::PtBr] {
            let dir = std::env::temp_dir().join(format!("dostoevsky-demo-test-{}-{lang:?}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            write_demo_project(&dir, lang).unwrap();

            let tree = project::scan(&dir);
            assert_eq!(tree.kind, Kind::Book);
            assert_eq!(tree.main.len(), 2, "two parts");
            let total_chapters: usize = tree.main.iter().map(|g| g.entries.len()).sum();
            assert_eq!(total_chapters, 6);
            assert!(!tree.notes.is_empty(), "notes folder populated");

            let chars = CharacterBook::load(&project::characters_path(&dir));
            assert_eq!(chars.characters.len(), 4);

            let pages = PageSetup::load(&project::pages_path(&dir));
            assert!(pages.title_page && pages.toc_page && pages.dedication_page && pages.epigraph_page);

            // Opening chapter has alternatives and comments ready to explore.
            let first = std::fs::read_to_string(&tree.main[0].entries[0].path).unwrap();
            let loaded = crate::format::load(&first);
            assert!(!loaded.doc.visible_groups().is_empty(), "alternatives present");
            assert!(!loaded.doc.comments().is_empty(), "comments present");

            let _ = std::fs::remove_dir_all(&dir);
        }
        assert_eq!(demo_pages_setup(&pt_br_copy()).toc_title, "Sumário");
    }
}
