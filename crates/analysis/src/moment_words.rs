//! The words by which `moments` tells a good opening from a poor one, by language, as `core` writes them. Languages stay
//! apart: the Czech "i" and "a" continue a sentence, the English ones open it. A word that means two things is in no
//! list, such as the German "sie", which is "she", "they" and the polite "you".

pub(crate) struct Lists {
    language: &'static str,
    /// Words that continue what was said before.
    pub continues: &'static str,
    /// Words that continue it too, unless the sentence asks: "Perché" is "because" and "why" in Italian.
    pub relative: &'static str,
    /// Words that point at something said before.
    pub points_back: &'static str,
    /// People and things a first sentence speaks of as known already, wherever in it they stand.
    pub known_already: &'static str,
    /// Openings that only clear the throat.
    pub throat: &'static str,
    pub viewer: &'static str,
    /// Phrases, parted by "|", whose "you" speaks to nobody.
    pub to_nobody: &'static str,
    /// Last words of a question that only asks for a nod: "It costs more, right?"
    pub nods: &'static str,
    /// Phrases no moment needs: greetings, thanks, requests to subscribe and what recognition makes up over silence.
    pub housekeeping: &'static str,
    /// Numbers worth remembering, unlike "one" or "two"; English and Czech ones are known to `phrasing`.
    pub numbers: &'static str,
}

/// The lists of `language`, if it has any.
pub(crate) fn of(language: &str) -> Option<&'static Lists> {
    LISTS.iter().find(|lists| lists.language == language)
}

const LISTS: &[Lists] = &[
    Lists {
        language: "en",
        continues: "and but or because which then also nor yet though although whereas while therefore thus hence however \
                    otherwise plus anyway anyways besides either neither like",
        relative: "",
        points_back: "he she it they him them her his its their that this these those it's that's he's she's they're \
                      there's such both",
        known_already: "he she him her his they them their",
        throat: "so well okay ok right yeah yes no um uh now alright",
        viewer: "you your you're you've you'll yours yourself",
        to_nobody: "you know|you see|thank you",
        nods: "right okay ok yeah huh correct no",
        housekeeping: "welcome to|welcome back|good morning|good afternoon|good evening|hello everyone|hi everyone|\
                       thank you very much|thank you so much|thank you all|thanks for watching|thank you for coming|\
                       thanks for listening|thank you for having|see you next|next question|any questions|\
                       one more question|last question|subscribe|sponsored|sponsor|patreon|newsletter|subtitles by",
        numbers: "",
    },
    Lists {
        language: "cs",
        continues: "a ale nebo protože který která které kteří pak potom takže tudíž proto však jenže jenomže přitom \
                    navíc taky také zároveň dále ani neboli čili což zatímco přestože ačkoli nicméně každopádně jinak i \
                    respektive totiž aby že když",
        relative: "",
        points_back: "on ona ono oni ony ho jeho jejich ji ní něj něm nich jim mu to ten ta ti ty toto tohle tento \
                      tahle tenhle tyhle tím tom toho tomu tam takový taková takové oba obě",
        known_already: "jeho jejich ho mu ji jí jim jemu němu něho něm nich nimi",
        throat: "no tak takže ano ne jo jasně dobře dobrý hm ehm prostě vlastně jako",
        viewer: "ty tě tobě ti tvůj tvoje vy vás vám vámi váš vaše vaši",
        to_nobody: "víte co|víš co|jak víte|jak vidíte",
        nods: "že jo ne viď viďte není",
        housekeeping: "dobrý den|dobré ráno|dobré odpoledne|dobrý večer|vítejte|vítám vás|ahoj všichni|\
                       děkuji za pozornost|děkuju za pozornost|díky za pozornost|děkuji vám|děkuju vám|moc děkuji|\
                       moc děkuju|děkuju moc|děkuji moc|moc díky|díky moc|na shledanou|nashledanou|odběr|odebírejte|\
                       sponzor|nějaké dotazy|nějaké otázky|nějaký dotaz|otázky prosím|máte někdo|další dotaz|\
                       titulky vytvořil",
        numbers: "",
    },
    Lists {
        language: "sk",
        continues: "a ale alebo pretože potom takže preto však lenže pritom navyše tiež zároveň ďalej ani čiže zatiaľ hoci napriek každopádne inak aj respektíve totiž aby že keď",
        relative: "ktorý ktorá ktoré ktorí",
        points_back: "on ona ono oni ony ho jeho jej ich ju nej neho ňom nich im mu to ten tá tí tie toto tento táto \
                      títo tieto tým tom toho tomu tam taký taká také obaja obe",
        known_already: "jeho ho mu ju jemu nemu neho ňom nich nimi",
        throat: "no tak takže áno nie jasne dobre hm ehm proste vlastne akože",
        viewer: "ty ťa teba tebe tvoj tvoja tvoje vy vás vám vami váš vaša vaše vaši",
        to_nobody: "viete čo|vieš čo|ako viete|ako vidíte",
        nods: "že nie však",
        housekeeping: "dobrý deň|dobré ráno|dobré popoludnie|dobrý večer|vitajte|vítam vás|ahojte všetci|\
                       ďakujem za pozornosť|ďakujem vám|ďakujem pekne|veľmi pekne ďakujem|do videnia|dovidenia|\
                       odoberajte|sponzor|nejaké otázky|ďalšia otázka|titulky vytvoril",
        numbers: "nula tri štyri päť šesť sedem osem deväť desať dvadsať tridsať päťdesiat sto tisíc milión miliónov \
                  miliarda",
    },
    Lists {
        language: "de",
        continues: "und aber oder denn weil dann danach deshalb deswegen daher darum jedoch dennoch trotzdem außerdem zudem auch sondern während obwohl sonst somit folglich allerdings dabei dazu damit dass sodass beziehungsweise",
        relative: "wobei weshalb",
        points_back: "er ihn ihm seine seinen seinem seiner dies diese dieser dieses diesen diesem jene jener jenes dort solche solcher solches beide beides",
        known_already: "er ihn ihm seine seinen seinem seiner",
        throat: "also ja nein naja nun gut okay ok äh ähm hm so genau tja",
        viewer: "du dich dir dein deine deinen deinem deiner euch euer eure",
        to_nobody: "weißt du|sag ich dir",
        nods: "oder ne nicht gell richtig stimmt ja",
        housekeeping: "guten tag|guten morgen|guten abend|herzlich willkommen|willkommen zurück|hallo zusammen|\
                       vielen dank|danke schön|dankeschön|danke fürs zuschauen|bis zum nächsten mal|auf wiedersehen|\
                       nächste frage|gibt es fragen|noch fragen|letzte frage|abonniert|abonniere|abonnieren|sponsor|\
                       gesponsert|untertitel",
        numbers: "null drei vier fünf sechs sieben acht neun zehn zwanzig dreißig vierzig fünfzig hundert tausend \
                  million millionen milliarde milliarden",
    },
    Lists {
        language: "pl",
        continues: "i a ale lub albo bo ponieważ potem więc dlatego jednak natomiast zresztą ponadto też także również ani czyli podczas chociaż choć mimo inaczej oraz żeby że gdy gdyż zatem",
        relative: "który która które którzy",
        points_back: "on ona ono oni one go jego jej ich ją niej niego nim nich im mu to ten ta te tego temu tym tam taki taka takie obaj obie oba",
        known_already: "jego go mu jemu niego nim nich nimi",
        throat: "no tak nie dobrze dobra okej ok hm yyy więc właśnie",
        viewer: "ty cię ciebie tobie twój twoja twoje wy was wam wami wasz wasza wasze",
        to_nobody: "wiesz co|wiecie co|jak wiecie|jak widzicie",
        nods: "nie prawda tak co",
        housekeeping: "dzień dobry|dobry wieczór|witam państwa|witajcie|cześć wszystkim|dziękuję za uwagę|\
                       dziękuję bardzo|bardzo dziękuję|dziękuję państwu|do widzenia|do zobaczenia|subskrybuj|\
                       subskrybujcie|sponsor|następne pytanie|ostatnie pytanie|napisy stworzone",
        numbers: "zero trzy cztery pięć sześć siedem osiem dziewięć dziesięć dwadzieścia trzydzieści pięćdziesiąt sto \
                  tysiąc tysiące tysięcy milion milionów miliard",
    },
    Lists {
        language: "es",
        continues: "y e pero o porque entonces luego también además aunque mientras sino ni así incluso",
        relative: "que cual cuales",
        points_back: "él ella ello ellos ellas le les eso esa ese esos esas esto este esta estos estas ahí allí aquello aquel aquella tal ambos ambas",
        known_already: "él ella ellos ellas",
        throat: "bueno pues sí no vale eh ehm bien claro ok",
        viewer: "tú ti te contigo tu tus tuyo usted ustedes vosotros vuestro vuestra os",
        to_nobody: "como te digo|te lo juro|ya te digo",
        nods: "no verdad eh vale sí cierto",
        housekeeping: "buenos días|buenas tardes|buenas noches|bienvenidos a|bienvenidos|hola a todos|muchas gracias|\
                       gracias por ver|gracias por su atención|hasta la próxima|hasta luego|siguiente pregunta|\
                       última pregunta|suscríbete|suscribirse|suscríbanse|patrocinador|patrocinado|\
                       subtítulos",
        numbers: "cero tres cuatro cinco seis siete ocho nueve diez veinte treinta cuarenta cincuenta cien ciento mil \
                  millón millones",
    },
    Lists {
        language: "fr",
        continues: "et mais ou car ainsi parce puis ensuite donc alors aussi cependant pourtant toutefois néanmoins sinon tandis quoique ni or d'ailleurs également enfin",
        relative: "qui que dont",
        points_back: "elle ils elles lui leur leurs son sa ses ça cela ceci ce cet cette ces c'est c'était celui celle ceux celles y là tel telle",
        known_already: "lui leur leurs",
        throat: "bon ben bah merci oui non ok d'accord euh voilà eh",
        viewer: "tu toi te t'as t'es ta tes vous votre vos",
        to_nobody: "s'il vous plaît|vous savez|tu sais|tu vois|vous voyez|je vous remercie",
        nods: "non hein d'accord ok oui",
        housekeeping: "bonjour à tous|bonjour tout le monde|bonjour|bonsoir|bienvenue|merci beaucoup|merci à tous|\
                       merci d'avoir regardé|merci de votre attention|au revoir|à la prochaine|question suivante|\
                       dernière question|abonnez-vous|abonne-toi|sponsor|sponsorisé|sous-titres|\
                       sous-titrage",
        numbers: "zéro trois quatre cinq six sept huit dix vingt trente quarante cinquante cent mille million millions milliard milliards",
    },
    Lists {
        language: "it",
        continues: "e ed ma o oppure poi quindi dunque anche inoltre però mentre sebbene né così allora infatti cioè ovvero comunque altrimenti pertanto",
        relative: "perché che cui",
        points_back: "lui esso essa essi loro suo sua suoi sue questo questa questi queste quello quella quelli quelle ciò lì là tale tali entrambi entrambe",
        known_already: "lui loro",
        throat: "allora beh bene sì no ok ecco ehm",
        viewer: "tu te ti tuo tua tuoi tue voi vi vostro vostra vostri",
        to_nobody: "ti dico|vi dico|vi ringrazio|ti giuro",
        nods: "no vero giusto ok sì eh",
        housekeeping: "buongiorno|buonasera|buon pomeriggio|benvenuti|ciao a tutti|grazie mille|molte grazie|\
                       grazie a tutti|grazie per l'attenzione|grazie per aver guardato|arrivederci|alla prossima|\
                       prossima domanda|ultima domanda|iscriviti|iscrivetevi|sponsor|sponsorizzato|\
                       sottotitoli",
        numbers: "zero tre quattro cinque sette otto nove dieci venti trenta quaranta cinquanta cento mille mila milione milioni miliardo miliardi",
    },
    Lists {
        language: "uk",
        continues: "і й та а але або бо тому потім отже проте однак зате також теж причому притому ані тобто поки хоча інакше щоб адже",
        relative: "який яка яке які коли",
        points_back: "він вона воно вони його її їх їй йому їм ним ними нього неї них це цей ця ці цього цьому той та \
                      ті того тому там такий така таке такі обидва обидві",
        known_already: "його йому ним ними нього них",
        throat: "ну так ні добре гаразд окей гм ем значить власне от",
        viewer: "ти тебе тобі тобою твій твоя твоє ви вас вам вами ваш ваша ваше ваші",
        to_nobody: "знаєш що|знаєте що|як ви знаєте|як бачите",
        nods: "так ні правда",
        housekeeping: "добрий день|доброго дня|доброго ранку|добрий вечір|вітаю вас|ласкаво просимо|привіт усім|\
                       дякую за увагу|дякую вам|щиро дякую|дуже дякую|до побачення|до зустрічі|підписуйтесь|\
                       підписуйтеся|спонсор|наступне запитання|останнє запитання|субтитри",
        numbers: "нуль три чотири п'ять шість сім вісім дев'ять десять двадцять тридцять п'ятдесят сто тисяча тисячі \
                  тисяч мільйон мільйонів мільярд",
    },
    Lists {
        language: "pt",
        continues: "e mas ou então depois também além embora enquanto senão nem assim portanto porém contudo inclusive aliás pois",
        relative: "porque que qual quais",
        points_back: "ele ela eles elas lhe lhes dele dela deles delas isso essa esse esses essas isto este esta estes estas ali lá aquilo aquele aquela tal ambos ambas",
        known_already: "ele ela eles elas dele dela deles delas",
        throat: "bom bem sim não tá ok hum então olha pronto",
        viewer: "você vocês tu te ti contigo teu tua teus tuas vosso",
        to_nobody: "você sabe|te juro|eu te digo",
        nods: "não né certo verdade sim tá",
        housekeeping: "bom dia|boa tarde|boa noite|bem-vindos|bem-vindo|olá pessoal|olá a todos|muito obrigado|\
                       muito obrigada|obrigado a todos|obrigado por assistir|obrigado pela atenção|até a próxima|\
                       até logo|próxima pergunta|última pergunta|inscreva-se|se inscreva|subscreva|\
                       patrocinador|patrocinado|legendas",
        numbers: "zero três quatro cinco seis sete oito nove dez vinte trinta quarenta cinquenta cem cento mil milhão \
                  milhões bilhão bilhões",
    },
];
