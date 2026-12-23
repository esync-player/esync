//! What style of music a song is, for the DJ's requests and mood map.
//!
//! Genre tags alone don't do: many files have none, and "Rock" on a pop
//! group's album says nothing. So well-known artists are in a list here, by
//! how they sound; anyone else goes by their tags, or by the tags on the rest
//! of their songs.

use crate::dj::Profile;
use crate::library::fold;
use std::collections::HashMap;
use std::sync::OnceLock;

/// The styles, as they're named to the DJ's writer. A song's styles are a
/// set of bits, one for each place in this list.
pub const STYLES: [&str; 33] = [
    "metal", "industrial", "punk", "hard rock", "classic rock", "alternative rock", "indie", "dream pop", "post-punk", "new wave", "synth-pop", "pop", "dance-pop", "k-pop", "disco", "funk", "soul", "r&b", "hip hop",
    "trip hop", "jazz", "blues", "country", "folk", "singer-songwriter", "classical", "film score", "ambient", "electronic", "house", "latin", "reggae", "standards",
];

/// A set of styles.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Styles(pub u64);

impl Styles {
    /// The styles in a comma-separated list; unknown names are left out.
    pub fn of(names: &str) -> Styles {
        Styles(names.split(',').filter_map(|n| STYLES.iter().position(|s| *s == n.trim())).fold(0, |a, k| a | 1 << k))
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn meets(self, other: Styles) -> bool {
        self.0 & other.0 != 0
    }

    pub fn and(self, other: Styles) -> Styles {
        Styles(self.0 | other.0)
    }

    pub fn without(self, other: Styles) -> Styles {
        Styles(self.0 & !other.0)
    }

    pub fn names(self) -> Vec<&'static str> {
        STYLES.iter().enumerate().filter(|(k, _)| self.0 & (1 << k) != 0).map(|(_, s)| *s).collect()
    }
}

/// How a style leans on the mood map, next to what was measured: (brighter,
/// more energetic). A slow metal song measures as calm; it isn't.
const LEANS: &[(&str, f64, f64)] = &[
    ("metal", -0.4, 1.1),
    ("industrial", -0.4, 0.9),
    ("punk", 0.0, 0.8),
    ("hard rock", 0.0, 0.7),
    ("alternative rock", -0.1, 0.25),
    ("post-punk", -0.3, 0.1),
    ("dance-pop", 0.3, 0.4),
    ("k-pop", 0.3, 0.4),
    ("house", 0.2, 0.4),
    ("disco", 0.5, 0.4),
    ("funk", 0.4, 0.3),
    ("hip hop", 0.0, 0.3),
    ("latin", 0.3, 0.2),
    ("trip hop", -0.3, -0.3),
    ("jazz", 0.1, -0.4),
    ("standards", 0.2, -0.5),
    ("folk", 0.1, -0.5),
    ("singer-songwriter", 0.0, -0.4),
    ("classical", 0.0, -0.6),
    ("film score", -0.1, -0.2),
    ("ambient", 0.0, -0.9),
    ("dream pop", 0.0, -0.3),
];

/// How a song of these styles leans: (brighter, more energetic).
pub fn lean(s: Styles) -> (f64, f64) {
    let on: Vec<&(&str, f64, f64)> = LEANS.iter().filter(|(n, _, _)| s.meets(Styles::of(n))).collect();
    let n = s.0.count_ones().max(1) as f64;
    (on.iter().map(|x| x.1).sum::<f64>() / n, on.iter().map(|x| x.2).sum::<f64>() / n)
}

/// Words in genre tags, and the styles they stand for. The first phrases
/// that match win: "industrial metal" isn't also plain "metal".
const TAGS: &[(&str, &str)] = &[
    ("industrial metal", "industrial,metal"),
    ("alternative metal", "metal,alternative rock"),
    ("nu metal", "metal"),
    ("metal", "metal"),
    ("metalcore", "metal"),
    ("grindcore", "metal"),
    ("industrial", "industrial"),
    ("ebm", "industrial"),
    ("post punk", "post-punk"),
    ("goth", "post-punk"),
    ("gothic", "post-punk"),
    ("darkwave", "post-punk,synth-pop"),
    ("punk", "punk"),
    ("hardcore", "punk"),
    ("grunge", "alternative rock"),
    ("hard rock", "hard rock"),
    ("arena rock", "hard rock"),
    ("progressive house", "house"),
    ("progressive", "classic rock"),
    ("progressif", "classic rock"),
    ("progressivo", "classic rock"),
    ("psychedelic", "classic rock"),
    ("classic rock", "classic rock"),
    ("southern rock", "classic rock"),
    ("rock roll", "classic rock"),
    ("rockabilly", "classic rock"),
    ("soft rock", "classic rock,singer-songwriter"),
    ("folk rock", "folk,classic rock"),
    ("indie folk", "folk,indie"),
    ("indie pop", "indie,pop"),
    ("indietronica", "indie,electronic"),
    ("indie", "indie"),
    ("shoegaze", "dream pop"),
    ("dream pop", "dream pop"),
    ("britpop", "alternative rock"),
    ("alternative r b", "r&b"),
    ("alternative", "alternative rock"),
    ("alt rock", "alternative rock"),
    ("alt country", "country,indie"),
    ("new wave", "new wave"),
    ("synth pop", "synth-pop"),
    ("synthpop", "synth-pop"),
    ("electro pop", "synth-pop,dance-pop"),
    ("electropop", "synth-pop,dance-pop"),
    ("art pop", "indie,pop"),
    ("dance pop", "dance-pop"),
    ("k pop", "k-pop"),
    ("j pop", "pop"),
    ("asian music", "k-pop"),
    ("disco", "disco"),
    ("acid jazz", "jazz,funk"),
    ("vocal jazz", "jazz,standards"),
    ("jazz", "jazz"),
    ("swing", "jazz,standards"),
    ("big band", "jazz,standards"),
    ("easy listening", "standards"),
    ("vocal", "standards"),
    ("funk", "funk"),
    ("neo soul", "soul,r&b"),
    ("soul", "soul"),
    ("motown", "soul"),
    ("gospel", "soul"),
    ("r b", "r&b"),
    ("rnb", "r&b"),
    ("r n b", "r&b"),
    ("trip hop", "trip hop"),
    ("downtempo", "trip hop,electronic"),
    ("rap", "hip hop"),
    ("hip hop", "hip hop"),
    ("hiphop", "hip hop"),
    ("trap", "hip hop"),
    ("blues", "blues"),
    ("bluegrass", "country,folk"),
    ("country", "country"),
    ("americana", "country,folk"),
    ("singer songwriter", "singer-songwriter"),
    ("acoustic", "singer-songwriter"),
    ("folk", "folk"),
    ("celtic", "folk"),
    ("classical", "classical"),
    ("classique", "classical"),
    ("opera", "classical"),
    ("piano", "classical"),
    ("musicals", "standards"),
    ("score", "film score"),
    ("scores", "film score"),
    ("soundtrack", "film score"),
    ("soundtracks", "film score"),
    ("film", "film score"),
    ("ambient", "ambient"),
    ("new age", "ambient"),
    ("chillout", "ambient,electronic"),
    ("house", "house"),
    ("techno", "house,electronic"),
    ("trance", "house,electronic"),
    ("drum bass", "electronic"),
    ("dubstep", "electronic"),
    ("idm", "electronic"),
    ("electronic", "electronic"),
    ("electronica", "electronic"),
    ("electronique", "electronic"),
    ("elettronica", "electronic"),
    ("electro", "electronic"),
    ("edm", "house"),
    ("dance", "dance-pop"),
    ("latin", "latin"),
    ("latino", "latin"),
    ("reggaeton", "latin,hip hop"),
    ("salsa", "latin"),
    ("bossa nova", "latin,jazz"),
    ("reggae", "reggae"),
    ("ska", "reggae,punk"),
    ("dub", "reggae"),
    ("dancehall", "reggae"),
];

/// Tags that say little. Used only when there's nothing better.
const VAGUE: &[(&str, &str)] = &[("pop", "pop"), ("rock", "classic rock,alternative rock")];

/// Well-known artists by how they sound. One can be on several lines.
const ARTISTS: &[(&str, &str)] = &[
    ("metal", "Altar of Plagues; Cradle of Filth; Coal Chamber; DevilDriver; Devil Driver; Deafheaven; Dimmu Borgir; Machine Head; Life of Agony; Drowning Pool; Metallica; Slayer; Megadeth; Anthrax; Black Sabbath; Iron Maiden; Judas Priest; Pantera; Sepultura; Slipknot; Korn; Mudvayne; Disturbed; Lamb of God; Mastodon; Gojira; Opeth; Meshuggah; Trivium; Bullet for My Valentine; Killswitch Engage; Avenged Sevenfold; System of a Down; Tool; Motorhead; Dio; Ozzy Osbourne; Testament; Exodus; Death; Cannibal Corpse; Type O Negative; Sleep; Electric Wizard; Dream Theater; Nightwish; Within Temptation; Arch Enemy; In Flames; Children of Bodom; Godsmack; Static-X; Mushroomhead; Lacuna Coil; Baroness; High on Fire; Kyuss; Ghost; Evanescence; Sabaton; Helloween; Behemoth; Emperor; Mayhem; Spiritbox; Sleep Token; Bring Me the Horizon"),
    ("metal,industrial", "Eisbrecher; Oomph!; Megaherz; MDFMK; Die Krupps; Slick Idiot; Pig; The 69 Eyes; Fear Factory; Rammstein; Ministry; White Zombie; Rob Zombie; Marilyn Manson; Powerman 5000; Prong; Godflesh; Strapping Young Lad; Orgy; Dope"),
    ("metal,alternative rock", "Deftones; Alice in Chains; Faith No More; Rage Against the Machine; Primus; Helmet; Chevelle; Breaking Benjamin; Staind; Sevendust; A Perfect Circle; Incubus; Audioslave; Soundgarden; Papa Roach; P.O.D.; Linkin Park; Three Days Grace"),
    ("metal,hip hop", "Limp Bizkit; Body Count; Kid Rock; Hollywood Undead"),
    ("industrial", "Leaether Strip; Juno Reactor; Razed in Black; Spahn Ranch; Funker Vogt; Bigod 20; Haujobb; Penal Colony; Apoptygma Berzerk; Wumpscut; Psyclon Nine; Executive Slacks; Android Lust; Nine Inch Nails; KMFDM; Skinny Puppy; Front 242; Front Line Assembly; Throbbing Gristle; Einsturzende Neubauten; Combichrist; VNV Nation; Covenant; Nitzer Ebb; Laibach; My Life with the Thrill Kill Kult; Pigface; Revolting Cocks; Foetus; Coil; 3TEETH; Hocico; Suicide Commando; Aesthetic Perfection; Stabbing Westward; Filter; Gravity Kills"),
    ("electronic,industrial", "How to Destroy Angels; Puscifer; Boy Harsher; Crystal Castles; Health; Alice Glass; Death Grips; Julien-K"),
    ("punk", "Ramones; The Clash; Sex Pistols; Dead Kennedys; Black Flag; Bad Brains; Minor Threat; Misfits; Bad Religion; NOFX; Rancid; Green Day; The Offspring; Blink-182; Sum 41; Pennywise; Descendents; Social Distortion; The Stooges; Iggy Pop; Buzzcocks; The Damned; Bikini Kill; Sleater-Kinney; Rise Against; Against Me!; Fugazi; Refused; IDLES; Amyl and the Sniffers; Turnstile"),
    ("punk,alternative rock", "AFI; My Chemical Romance; Fall Out Boy; Paramore; Panic! at the Disco; Jimmy Eat World; Taking Back Sunday; The Used; Thursday; Brand New; New Found Glory; Good Charlotte; Simple Plan; Avril Lavigne; Hole; L7; Babes in Toyland; Garbage; Machine Gun Kelly; Olivia Rodrigo"),
    ("hard rock", "AC/DC; Aerosmith; Guns N' Roses; Van Halen; Kiss; Def Leppard; Motley Crue; Bon Jovi; Scorpions; Whitesnake; Deep Purple; Queens of the Stone Age; Foo Fighters; Velvet Revolver; The Darkness; Wolfmother; Royal Blood; Nickelback; Shinedown; Alter Bridge; Creed; Buckcherry; Alice Cooper; Joan Jett & the Blackhearts; Joan Jett; Heart; Skid Row; Poison; Twisted Sister; Ratt; Cinderella; Extreme; Living Colour; Greta Van Fleet; The Cult"),
    ("classic rock", "Led Zeppelin; The Rolling Stones; The Who; The Beatles; Pink Floyd; The Doors; Jimi Hendrix; The Jimi Hendrix Experience; Cream; Queen; Eagles; Fleetwood Mac; Tom Petty and the Heartbreakers; Tom Petty; Creedence Clearwater Revival; Lynyrd Skynyrd; The Allman Brothers Band; ZZ Top; Steve Miller Band; Boston; Journey; Foreigner; Styx; Kansas; Rush; Yes; Genesis; King Crimson; Jethro Tull; Electric Light Orchestra; Supertramp; The Kinks; The Yardbirds; The Animals; The Byrds; Jefferson Airplane; Grateful Dead; Santana; Bruce Springsteen; Bob Seger; John Mellencamp; Dire Straits; Bad Company; Free; Traffic; Wings; Paul McCartney; George Harrison; John Lennon; Ringo Starr; Stevie Nicks; Lindsey Buckingham; Eric Clapton; Elvis Presley; Chuck Berry; Buddy Holly; Little Richard; Jerry Lee Lewis; Roy Orbison; The Beach Boys; Peter Gabriel; David Bowie; T. Rex; Mott the Hoople; Roxy Music; Lou Reed; The Velvet Underground; Patti Smith; Peter Frampton; REO Speedwagon; Toto; Chicago; The Guess Who; Blue Oyster Cult; Thin Lizzy; Black Crowes; The Black Crowes; Meat Loaf; Don Henley; Joe Walsh; Van Morrison; Steely Dan; The Moody Blues; Procol Harum; Emerson, Lake & Palmer; Marillion"),
    ("singer-songwriter,classic rock", "Elton John; Billy Joel; Carole King; James Taylor; Jackson Browne; Cat Stevens; Yusuf; Neil Young; Crosby, Stills & Nash; Crosby, Stills, Nash & Young; America; Bread; Carly Simon; Harry Nilsson; Warren Zevon; Randy Newman; Todd Rundgren; Joe Cocker; Rod Stewart; Bonnie Raitt; Rickie Lee Jones; Carpenters; The Carpenters; Gerry Rafferty; Seals and Crofts; Dan Fogelberg; Linda Ronstadt; Neil Diamond"),
    ("alternative rock", "New Radicals; Lenny Kravitz; Tom Morello; Semisonic; Dishwalla; The Verve Pipe; Fuel; Sugar Ray; Smash Mouth; Nirvana; Pearl Jam; Stone Temple Pilots; Smashing Pumpkins; The Smashing Pumpkins; Radiohead; R.E.M; R.E.M.; U2; Pixies; Sonic Youth; Dinosaur Jr.; Weezer; Red Hot Chili Peppers; Jane's Addiction; Muse; Placebo; Bush; Live; Collective Soul; Candlebox; Everclear; Third Eye Blind; Matchbox Twenty; Goo Goo Dolls; Counting Crows; Gin Blossoms; Blind Melon; Spin Doctors; Silverchair; Oasis; Blur; Pulp; Suede; The Verve; Supergrass; Ash; Manic Street Preachers; Feeder; 311; Cake; Beck; Ween; They Might Be Giants; Barenaked Ladies; Toadies; Our Lady Peace; Veruca Salt; The Breeders; Belly; Alanis Morissette; The Cranberries; Dolores O'Riordan; No Doubt; Kings of Leon; The Killers; Thirty Seconds to Mars; 30 Seconds to Mars; Imagine Dragons; Twenty One Pilots; Mad Season; Temple of the Dog; Chris Cornell; Screaming Trees; Mudhoney; Melvins; Marcy Playground; Eels; Soul Asylum; The Replacements; Husker Du; The Wallflowers; Better Than Ezra; Switchfoot; Lifehouse; Train"),
    ("indie", "Arcade Fire; Arctic Monkeys; The Strokes; Vampire Weekend; Modest Mouse; Death Cab for Cutie; The Shins; Spoon; Wilco; Yo La Tengo; Pavement; Built to Spill; Neutral Milk Hotel; Belle and Sebastian; Interpol; Bloc Party; Franz Ferdinand; The White Stripes; The Black Keys; Jack White; Cage the Elephant; Portugal. The Man; Foster the People; Tame Impala; MGMT; Phoenix; Mac DeMarco; Real Estate; Car Seat Headrest; Snail Mail; Soccer Mommy; Japanese Breakfast; Mitski; Big Thief; Alvvays; Wolf Alice; The National; TV on the Radio; Yeah Yeah Yeahs; Metric; Broken Social Scene; Stars; Feist; St. Vincent; Dirty Projectors; Animal Collective; Grizzly Bear; Of Montreal; Guster; Florence + the Machine; Florence and the Machine; alt-J; Glass Animals; Local Natives; Haim; Wet Leg; Fontaines D.C.; Black Country, New Road; Black Midi; King Gizzard & the Lizard Wizard; Khruangbin; Clairo; Beabadoobee; Boygenius; Lucy Dacus; Julien Baker; Phoebe Bridgers; Angel Olsen; Sharon Van Etten; Cat Power; PJ Harvey; Weyes Blood; Father John Misty; Perfume Genius; Rilo Kiley; Jenny Lewis; Bright Eyes; Elbow; Doves; Keane; Coldplay; Snow Patrol; Travis; Broken Bells; Gnarls Barkley; Danger Mouse"),
    ("dream pop", "Cocteau Twins; My Bloody Valentine; Slowdive; Ride; Lush; Mazzy Star; Beach House; Cigarettes After Sex; Galaxie 500; The Jesus and Mary Chain; Spiritualized; M83; DIIV; Wild Nothing; Alvvays; Warpaint; The xx; Romy; Lana Del Rey; Julee Cruise; Hope Sandoval & the Warm Inventions; This Mortal Coil; Blonde Redhead; Broadcast; Air; Sigur Ros; Explosions in the Sky; Mogwai; Daughter; London Grammar; Men I Trust; Still Corners; Chromatics; Ethel Cain; Purity Ring; Grouper"),
    ("post-punk", "Gene Loves Jezebel; Switchblade Symphony; Alien Sex Fiend; Rosetta Stone; 45 Grave; The Wake; London After Midnight; Sex Gang Children; Specimen; Joy Division; Siouxsie and the Banshees; Bauhaus; The Cure; The Sisters of Mercy; Echo & the Bunnymen; Gang of Four; Wire; Public Image Ltd; Killing Joke; The Fall; Magazine; The Psychedelic Furs; Clan of Xymox; Peter Murphy; Love and Rockets; The Mission; Fields of the Nephilim; Christian Death; Dead Can Dance; The Birthday Party; Nick Cave & the Bad Seeds; Swans; She Wants Revenge; Molchat Doma; Drab Majesty; Lebanon Hanover; ††† (Crosses); Crosses; The Smiths; Morrissey"),
    ("new wave", "Blondie; Debbie Harry; Talking Heads; Devo; The Cars; The B-52's; The B-52s; The Police; Elvis Costello; Duran Duran; Culture Club; Boy George; Adam and the Ants; Adam Ant; The Go-Go's; Bangles; The Bangles; Berlin; Missing Persons; A Flock of Seagulls; Spandau Ballet; Simple Minds; INXS; Tears for Fears; Thompson Twins; Howard Jones; The Fixx; Oingo Boingo; Squeeze; XTC; The Pretenders; Pretenders; Billy Idol; Eurythmics; Annie Lennox; Bow Wow Wow; Men at Work; Modern English; When in Rome; Kate Bush; Cyndi Lauper; Wall of Voodoo; Toni Basil"),
    ("synth-pop", "Shiny Toy Guns; Trans-X; Cetu Javu; Real Life; Dead or Alive; ABC; Taco; Imogen Heap; Frou Frou; Santigold; Blood Orange; Depeche Mode; New Order; Pet Shop Boys; Erasure; Yazoo; Yaz; The Human League; Orchestral Manoeuvres in the Dark; OMD; Soft Cell; Gary Numan; Kraftwerk; Ultravox; Visage; Bronski Beat; The Communards; Heaven 17; a-ha; Alphaville; Information Society; Blaqk Audio; CHVRCHES; La Roux; Ladytron; Goldfrapp; Hot Chip; Empire of the Sun; Cut Copy; Future Islands; Passion Pit; Owl City; The Knife; Robyn; Poliça; Phantogram; Grimes; Little Boots; Ladyhawke; Years & Years; Scissor Sisters; Fischerspooner; Miss Kittin; Desire; The Midnight; Gunship; FM-84; Timecop1983; Kavinsky; Electric Youth; Dave Gahan; Martin Gore; Hurts; Lorde; Christine and the Queens; Parcels"),
    ("pop", "Madonna; Michael Jackson; Taylor Swift; Mariah Carey; Celine Dion; Whitney Houston; Adele; Ed Sheeran; Katy Perry; Miley Cyrus; Demi Lovato; Selena Gomez; Justin Bieber; Shawn Mendes; Harry Styles; One Direction; Backstreet Boys; *NSYNC; Spice Girls; Melanie C; Geri Halliwell; Take That; Westlife; Robbie Williams; Kelly Clarkson; Pink; P!nk; Gwen Stefani; Maroon 5; OneRepublic; Bruno Mars; Sam Smith; Sia; Halsey; Billie Eilish; Sabrina Carpenter; Tate McRae; Meghan Trainor; Ellie Goulding; Jessie J; Leona Lewis; ABBA; Cher; Phil Collins; Lionel Richie; George Michael; Wham!; Hall & Oates; Daryl Hall & John Oates; Huey Lewis and the News; Paula Abdul; Debbie Gibson; Tiffany; Belinda Carlisle; Tina Turner; Pat Benatar; Kesha; Ke$ha; Shakira; Jennifer Lopez; Christina Aguilera; Natalie Imbruglia; Dido; Jewel; Savage Garden; Hanson; Vanessa Carlton; Michelle Branch; Troye Sivan; Conan Gray; Benson Boone; Chappell Roan; Tove Lo; Bebe Rexha; Lewis Capaldi; Teddy Swims; Lizzo; Doja Cat; Lil Nas X; Bonnie Tyler; Laura Branigan; Roxette; Ace of Base"),
    ("dance-pop", "Shygirl; Rebecca Black; Traci Lords; will.i.am; ADELA; Felix da Housecat; Toto Coelo; Ibibio Sound Machine; Kylie Minogue; Britney Spears; Lady Gaga; Dua Lipa; Charli XCX; Rihanna; Ariana Grande; Pussycat Dolls; The Pussycat Dolls; Fergie; The Black Eyed Peas; Black Eyed Peas; Pitbull; Flo Rida; Jennifer Lopez; Ava Max; Rita Ora; Kim Petras; Slayyyter; Ashnikko; Alaska Thunderfuck; Bimini; RuPaul; Trixie Mattel; Adam Lambert; Girls Aloud; Sugababes; Steps; S Club 7; Aqua; Vengaboys; C+C Music Factory; Technotronic; Crystal Waters; Deee-Lite; Deee Lite; La Bouche; Real McCoy; Haddaway; Snap!; Corona; Robin S; Culture Beat; 2 Unlimited; Brooke Candy; Cobrah; Peaches; PinkPantheress; Sophie; Rina Sawayama; Janet Jackson; Paula Abdul; Lizzo; Kesha; Bebe Rexha; Jessie Ware; Roisin Murphy; Moloko; Zara Larsson; Addison Rae"),
    ("k-pop", "BTS; BLACKPINK; aespa; LE SSERAFIM; NewJeans; TWICE; Red Velvet; ITZY; IVE; Stray Kids; SEVENTEEN; EXO; BIGBANG; Girls' Generation; SHINee; NCT 127; ATEEZ; ENHYPEN; TOMORROW X TOGETHER; (G)I-DLE; KATSEYE; Jennie; Lisa; Rose; Jung Kook; Jimin; PSY; 2NE1; MAMAMOO; ILLIT; BABYMONSTER; HUNTR/X"),
    ("disco", "Donna Summer; Chic; Bee Gees; Gloria Gaynor; Sister Sledge; KC and the Sunshine Band; Village People; The Trammps; Boney M.; Boney M; Sylvester; Thelma Houston; Baccara; Cerrone; Giorgio Moroder; Diana Ross; Evelyn \"Champagne\" King; Anita Ward; Grace Jones; ABBA; Rose Royce; Lipps, Inc.; Lipps Inc.; Amii Stewart; Tavares; Heatwave; Purple Disco Machine; Sophie Ellis-Bextor"),
    ("funk", "Prince; Parliament; Funkadelic; James Brown; Sly & the Family Stone; Sly and the Family Stone; Earth, Wind & Fire; Kool & the Gang; The Gap Band; Zapp; Zapp & Roger; Cameo; Rick James; Bootsy Collins; Ohio Players; The Isley Brothers; War; Commodores; Average White Band; Tower of Power; Jamiroquai; Vulfpeck; Cory Wong; Lettuce; The Meters; Morris Day; The Time; Vanity 6; Sheila E.; George Clinton; Rufus; Thundercat; Anderson .Paak; Silk Sonic; Janelle Monae; Con Funk Shun; Chaka Khan"),
    ("soul", "The Ronettes; Minnie Riperton; The Shirelles; The Crystals; Martha Reeves & the Vandellas; Tina Turner; Patti LaBelle; Labelle; Gladys Knight; Aretha Franklin; Marvin Gaye; Stevie Wonder; Otis Redding; Al Green; Sam Cooke; Smokey Robinson; The Temptations; The Supremes; Four Tops; The Jackson 5; Gladys Knight & the Pips; Curtis Mayfield; Bill Withers; Isaac Hayes; Roberta Flack; Donny Hathaway; Etta James; Wilson Pickett; Percy Sledge; Ben E. King; Ray Charles; Dusty Springfield; Teddy Pendergrass; The O'Jays; The Spinners; The Stylistics; Barry White; Luther Vandross; Anita Baker; Sade; Amy Winehouse; Sharon Jones & the Dap-Kings; Charles Bradley; Alabama Shakes; Brittany Howard; Leon Bridges; Michael Kiwanuka; Raphael Saadiq; Solange; Erykah Badu; Jill Scott; D'Angelo; Maxwell; India.Arie; Lauryn Hill; Ms. Lauryn Hill; Corinne Bailey Rae; Duffy; Adele; Joss Stone; Aloe Blacc; Hozier; Terence Trent D'Arby; Seal; Simply Red; Lisa Stansfield; Nina Simone; Durand Jones & the Indications; Thee Sacred Souls; Black Pumas; Cleo Sol; Sault"),
    ("r&b", "DeBarge; Cherrelle; Chloe x Halle; Chloe × Halle; Halle; Blood Orange; Whitney Houston; Beyonce; Destiny's Child; TLC; Aaliyah; Mary J. Blige; Brandy; Monica; Toni Braxton; En Vogue; SWV; Xscape; Boyz II Men; Jodeci; Babyface; Usher; Ne-Yo; Chris Brown; Trey Songz; R. Kelly; Ginuwine; Mya; Ashanti; Ciara; Kelis; Kelly Rowland; Keyshia Cole; Alicia Keys; John Legend; Frank Ocean; The Weeknd; Miguel; SZA; Kehlani; Jhene Aiko; Summer Walker; H.E.R.; Tinashe; Teyana Taylor; Victoria Monet; Daniel Caesar; Giveon; Brent Faiyaz; Bryson Tiller; PARTYNEXTDOOR; 6LACK; Tems; Coco Jones; Muni Long; Ella Mai; Snoh Aalegra; Janet Jackson; Rihanna; Justin Timberlake; Timbaland; Erykah Badu; D'Angelo; Maxwell; Lauryn Hill; Ms. Lauryn Hill; NERD; N.E.R.D; FKA twigs; Kali Uchis; Steve Lacy; Tyla; Color Me Badd; New Edition; Bell Biv DeVoe; Bobby Brown; Mariah Carey; Craig David"),
    ("hip hop", "Offset; Quavo; Rae Sremmurd; Big Grams; Yung Lean; Metro Boomin; Larry June; Swae Lee; Trippie Redd; Snoop Dogg; Dr. Dre; 2Pac; The Notorious B.I.G.; Nas; Jay-Z; Eminem; 50 Cent; OutKast; Big Boi; Andre 3000; Kanye West; Lil Wayne; Drake; Kendrick Lamar; J. Cole; Busta Rhymes; Missy Elliott; Beastie Boys; Public Enemy; N.W.A; Ice Cube; Ice-T; Run-D.M.C.; Run DMC; LL Cool J; Salt 'N' Pepa; Salt-N-Pepa; Queen Latifah; MC Lyte; Rakim; Eric B. & Rakim; Wu-Tang Clan; RZA; GZA; Ghostface Killah; Raekwon; Method Man; Redman; Ol' Dirty Bastard; DMX; Ja Rule; Ludacris; T.I.; Young Jeezy; Rick Ross; Future; Migos; Travis Scott; A$AP Rocky; A$AP Ferg; ScHoolboy Q; Vince Staples; Danny Brown; Tyler, The Creator; Earl Sweatshirt; Mac Miller; Childish Gambino; Chance the Rapper; Logic; Big Sean; Meek Mill; Pusha T; Clipse; Freddie Gibbs; Madvillain; MF DOOM; Run the Jewels; Killer Mike; El-P; Bone Thugs-n-Harmony; Three 6 Mafia; UGK; Scarface; Geto Boys; Goodie Mob; CeeLo Green; Lil' Kim; Foxy Brown; Da Brat; Trina; Eve; Nicki Minaj; Cardi B; Megan Thee Stallion; Doja Cat; Latto; GloRilla; Ice Spice; Flo Milli; Rico Nasty; Doechii; Sukihana; Tierra Whack; Leikeli47; Mykki Blanco; Little Simz; Rapsody; Saul Williams; M.I.A.; MIA; Azealia Banks; Don Toliver; Lil Uzi Vert; Playboi Carti; 21 Savage; Post Malone; Juice WRLD; XXXTENTACION; Lil Nas X; Coolio; Warren G; Nate Dogg; Tha Dogg Pound; Kurupt; Cypress Hill; House of Pain; Naughty by Nature; Fugees; Wyclef Jean; Coi Leray; City Girls; JT; Chief Keef; Gucci Mane; 2 Chainz; Lil Jon; Nelly; Chingy; Juvenile; Master P; Macklemore & Ryan Lewis; Central Cee; Stormzy; Skepta; Dave; The Halluci Nation; A Tribe Called Red"),
    ("hip hop,jazz", "A Tribe Called Quest; De La Soul; Digable Planets; Guru; Gang Starr; The Roots; Common; Mos Def; Talib Kweli; Black Star; Nujabes; J Dilla; Slum Village; Jurassic 5; The Pharcyde; Us3; Arrested Development; BADBADNOTGOOD; Robert Glasper; Noname"),
    ("trip hop", "Portishead; Massive Attack; Tricky; Morcheeba; Sneaker Pimps; Zero 7; Thievery Corporation; Lamb; Hooverphonic; Bonobo; DJ Shadow; UNKLE; Kruder & Dorfmeister; Bjork; Beth Gibbons; Air; Nightmares on Wax; Emancipator; Tosca; Gorillaz; FKA twigs; Archive; Cibo Matto; Everything but the Girl"),
    ("jazz", "Miles Davis; John Coltrane; Duke Ellington; Thelonious Monk; Charles Mingus; Dave Brubeck; The Dave Brubeck Quartet; Bill Evans; Herbie Hancock; Chet Baker; Stan Getz; Art Blakey; Sonny Rollins; Cannonball Adderley; Charlie Parker; Dizzy Gillespie; Wes Montgomery; Vince Guaraldi Trio; Vince Guaraldi; Weather Report; Pat Metheny; Chick Corea; Keith Jarrett; Kamasi Washington; Esperanza Spalding; Gregory Porter; Diana Krall; Norah Jones; Cassandra Wilson; Laufey; Nina Simone; Louis Armstrong; Billie Holiday; Ella Fitzgerald; Sarah Vaughan; Dinah Washington; Oscar Peterson; Count Basie; Benny Goodman; Glenn Miller; Django Reinhardt; Melody Gardot; Madeleine Peyroux; Jamie Cullum; Samara Joy"),
    ("standards", "Eartha Kitt; Nancy Sinatra; Frank Sinatra; Nat King Cole; Tony Bennett; Dean Martin; Ella Fitzgerald; Louis Armstrong; Billie Holiday; Bing Crosby; Perry Como; Andy Williams; Johnny Mathis; Sammy Davis Jr.; Peggy Lee; Rosemary Clooney; Doris Day; Judy Garland; Barbra Streisand; Michael Buble; Harry Connick Jr.; Harry Connick, Jr.; Natalie Cole; Julie London; Patsy Cline; Engelbert Humperdinck; Tom Jones; Burt Bacharach; Dionne Warwick; Liza Minnelli; Bobby Darin; The Ink Spots; The Platters; Josh Groban; Diana Krall; Laufey"),
    ("blues", "B.B. King; Muddy Waters; Howlin' Wolf; John Lee Hooker; Robert Johnson; Stevie Ray Vaughan; Stevie Ray Vaughan and Double Trouble; Buddy Guy; Etta James; Albert King; Freddie King; Janis Joplin; Gary Clark Jr.; Joe Bonamassa; Bonnie Raitt; Keb' Mo'; Taj Mahal; Susan Tedeschi; Tedeschi Trucks Band; George Thorogood & the Destroyers; Big Mama Thornton; Valerie June; Christone \"Kingfish\" Ingram; Peter Green"),
    ("country", "K.T. Oslin; Crystal Gayle; Pam Tillis; Suzy Bogguss; Johnny Cash; Willie Nelson; Waylon Jennings; Merle Haggard; Hank Williams; George Jones; Dolly Parton; Loretta Lynn; Patsy Cline; Tammy Wynette; Kenny Rogers; Garth Brooks; George Strait; Alan Jackson; Reba McEntire; Reba; Shania Twain; Faith Hill; Tim McGraw; Trisha Yearwood; Martina McBride; Jo Dee Messina; Sara Evans; Joe Nichols; Wynonna Judd; Wynonna; The Judds; Dixie Chicks; The Chicks; Brooks & Dunn; Toby Keith; Kenny Chesney; Brad Paisley; Keith Urban; Carrie Underwood; Miranda Lambert; Kacey Musgraves; Chris Stapleton; Luke Combs; Luke Bryan; Morgan Wallen; Zach Bryan; Tyler Childers; Sturgill Simpson; Jason Isbell; Orville Peck; Lainey Wilson; Clint Black; Travis Tritt; Randy Travis; Vince Gill; LeAnn Rimes; Lee Ann Womack; Rascal Flatts; Lady A; Lady Antebellum; Blake Shelton; Jason Aldean; Eric Church; Dwight Yoakam; Emmylou Harris; k.d. lang; Lyle Lovett; Glen Campbell; John Denver; Charley Pride; Mickey Guyton; Brandi Carlile"),
    ("folk", "case/lang/veirs; Laura Veirs; Neko Case; Bob Dylan; Joni Mitchell; Simon & Garfunkel; Paul Simon; Leonard Cohen; Nick Drake; Joan Baez; Woody Guthrie; Pete Seeger; Peter, Paul and Mary; Donovan; John Denver; Cat Stevens; Gordon Lightfoot; John Prine; Townes Van Zandt; Fleet Foxes; Bon Iver; Iron & Wine; Sufjan Stevens; Jose Gonzalez; The Lumineers; Mumford & Sons; Of Monsters and Men; First Aid Kit; The Civil Wars; The Avett Brothers; The Head and the Heart; Gregory Alan Isakov; Joanna Newsom; Devendra Banhart; Vashti Bunyan; Judy Collins; Sandy Denny; Fairport Convention; Gillian Welch; Alison Krauss; Alison Krauss & Union Station; Nickel Creek; Punch Brothers; The Tallest Man on Earth; Laura Marling; Big Thief; Adrianne Lenker; Valerie June; Tracy Chapman; Otyken; The Weepies; Novo Amor; Phoebe Bridgers; Angus & Julia Stone; Noah Kahan; Loreena McKennitt; Clannad; The Pogues; Heilung; Wardruna"),
    ("singer-songwriter", "Sarah McLachlan; Tori Amos; Fiona Apple; Ani DiFranco; Sheryl Crow; Jewel; Dido; Suzanne Vega; Natalie Merchant; 10,000 Maniacs; Indigo Girls; Melissa Etheridge; Shawn Colvin; Aimee Mann; Elliott Smith; Jeff Buckley; Damien Rice; Glen Hansard; David Gray; Jack Johnson; John Mayer; Jason Mraz; Ray LaMontagne; Ben Harper; Ben Howard; Ben Folds; Rufus Wainwright; Regina Spektor; Ingrid Michaelson; Sara Bareilles; Colbie Caillat; Norah Jones; Katie Melua; KT Tunstall; Amos Lee; Dave Matthews Band; Dave Matthews; Tracy Chapman; Joan Osborne; Paula Cole; Lisa Loeb; Beth Orton; Gracie Abrams; Lizzy McAlpine; Phoebe Bridgers; Holly Humberstone; Ed Sheeran; Passenger; James Blunt; James Bay; Hozier; Lewis Capaldi; Vance Joy; Birdy; Dermot Kennedy; Brandi Carlile; Mitski; Billie Eilish; Lana Del Rey; Taylor Swift; Adele; Sam Smith"),
    ("classical", "Ludwig van Beethoven; Beethoven; Johann Sebastian Bach; Bach; Wolfgang Amadeus Mozart; Mozart; Frederic Chopin; Chopin; Claude Debussy; Erik Satie; Franz Schubert; Johannes Brahms; Antonio Vivaldi; Pyotr Ilyich Tchaikovsky; Tchaikovsky; Sergei Rachmaninoff; Maurice Ravel; Igor Stravinsky; Gustav Mahler; Richard Wagner; Franz Liszt; Felix Mendelssohn; Robert Schumann; George Frideric Handel; Joseph Haydn; Antonin Dvorak; Edvard Grieg; Philip Glass; Arvo Part; Steve Reich; Yo-Yo Ma; Lang Lang; Itzhak Perlman; Glenn Gould; Andrea Bocelli; Luciano Pavarotti; London Symphony Orchestra; Berliner Philharmoniker; Vienna Philharmonic; The Piano Guys; 2CELLOS; Lindsey Stirling"),
    ("classical,ambient", "Ludovico Einaudi; Max Richter; Olafur Arnalds; Nils Frahm; Yiruma; Joep Beving; Johann Johannsson; Hania Rani; Dustin O'Halloran; Ryuichi Sakamoto; Peter Broderick; George Winston; Agnes Obel"),
    ("film score", "John Williams; Hans Zimmer; Howard Shore; Danny Elfman; Ennio Morricone; James Horner; Jerry Goldsmith; Alan Silvestri; Thomas Newman; Alexandre Desplat; Michael Giacchino; Ramin Djawadi; Bear McCreary; Don Davis; Vangelis; Trent Reznor and Atticus Ross; Trent Reznor & Atticus Ross; Cliff Martinez; Clint Mansell; Hildur Gudnadottir; Joe Hisaishi; Nobuo Uematsu; 植松伸夫; Yoko Shimomura; Koji Kondo; Yasunori Mitsuda; Masashi Hamauzu; Hitoshi Sakimoto; Austin Wintory; Lena Raine; Christopher Larkin; Jeremy Soule; Gustavo Santaolalla; Angelo Badalamenti; Ludwig Goransson; John Barry; Bernard Herrmann; Yoko Kanno"),
    ("film score", "Disney; Lin-Manuel Miranda; Idina Menzel; Bette Midler; Original Broadway Cast; Original Broadway Cast of Hamilton; Stephen Sondheim; Andrew Lloyd Webber; Alan Menken"),
    ("ambient", "Brian Eno; Aphex Twin; Stars of the Lid; Tim Hecker; William Basinski; Harold Budd; The Orb; Biosphere; Enya; Enigma; Deep Forest; Carbon Based Lifeforms; Tycho; Hiroshi Yoshimura; Marconi Union; Moby; Jon Hopkins; Steve Roach; Tangerine Dream; Jean-Michel Jarre; Helios; Hammock; A Winged Victory for the Sullen; Eluvium"),
    ("electronic", "Aphex Twin; Boards of Canada; Autechre; Squarepusher; Four Tet; Burial; Caribou; Jon Hopkins; Bonobo; Tycho; Flying Lotus; Thom Yorke; Atoms for Peace; Jamie xx; James Blake; Moderat; Apparat; Modeselektor; Bjork; Arca; Eartheater; Sophie; The Chemical Brothers; The Prodigy; Underworld; Orbital; Leftfield; Fatboy Slim; Moby; Daft Punk; Justice; Digitalism; Boys Noize; Gesaffelstein; Kavinsky; SebastiAn; Mr. Oizo; Simian Mobile Disco; LCD Soundsystem; Flume; ODESZA; Porter Robinson; Madeon; Rezz; Skrillex; NERO; Pendulum; Chase & Status; Sub Focus; Bassnectar; Rustie; Hudson Mohawke; TNGHT; Oneohtrix Point Never; Nicolas Jaar; Floating Points; Bicep; Overmono; Fred again..; Sylvan Esso; Little Dragon; SBTRKT; Mount Kimbie; Purity Ring; Yves Tumor; Kelela; Goldie; Roni Size; LTJ Bukem; Amon Tobin; The Avalanches; Royksopp; Trentemoller; Massive Attack; Basement Jaxx; Gorillaz"),
    ("house", "Boys Noize; Wolfgang Gartner; The Chemical Brothers; The Prodigy; Justice; Digitalism; Gesaffelstein; SebastiAn; Mr. Oizo; Simian Mobile Disco; Skrillex; NERO; Pendulum; Chase & Status; Sub Focus; Bassnectar; Rezz; Fatboy Slim; Underworld; Leftfield; Rustie; TNGHT; Hudson Mohawke; Kaskade; deadmau5; Daft Punk; Disclosure; Avicii; Swedish House Mafia; David Guetta; Calvin Harris; Tiesto; Armin van Buuren; Above & Beyond; Paul van Dyk; Paul Oakenfold; Ferry Corsten; ATB; Galantis; Zedd; Eric Prydz; Fisher; Chris Lake; John Summit; Dom Dolla; Kaytranada; Peggy Gou; Duke Dumont; Gorgon City; MK; Frankie Knuckles; Larry Heard; Robin S; Crystal Waters; CeCe Peniston; Masters at Work; Armand Van Helden; Basement Jaxx; Groove Armada; Bob Sinclar; Cascada; Benny Benassi; Steve Aoki; Martin Garrix; Marshmello; The Chainsmokers; Kygo; Robin Schulz; Lane 8; Ben Bohmer; Rufus Du Sol; RUFUS DU SOL; Carl Cox; Jeff Mills; Derrick May; Richie Hawtin; Charlotte de Witte; Amelie Lens; Honey Dijon; Romy; Diplo; Major Lazer; Afrojack; Hardwell; Darude; Alice Deejay; Eiffel 65"),
    ("latin", "Bad Bunny; J Balvin; Daddy Yankee; Karol G; Rosalia; Ozuna; Maluma; Shakira; Enrique Iglesias; Marc Anthony; Ricky Martin; Luis Fonsi; Juanes; Santana; Celia Cruz; Buena Vista Social Club; Tito Puente; Selena; Gloria Estefan; Miami Sound Machine; Mana; Cafe Tacvba; Peso Pluma; Natalia Lafourcade; Joao Gilberto; Astrud Gilberto; Antonio Carlos Jobim; Sergio Mendes; Gilberto Gil; Caetano Veloso; Rodrigo y Gabriela; Gipsy Kings; Kali Uchis; Rauw Alejandro"),
    ("reggae", "Bob Marley & the Wailers; Bob Marley; Peter Tosh; Jimmy Cliff; Toots and the Maytals; Burning Spear; Steel Pulse; UB40; Sublime; Damian Marley; Ziggy Marley; Sean Paul; Shaggy; Inner Circle; Matisyahu; Slightly Stoopid; Rebelution; Stick Figure; Koffee; Chronixx; Protoje; The Specials; Madness; Lee \"Scratch\" Perry; King Tubby; Desmond Dekker; Third World; Big Mountain; Maxi Priest"),
];

/// Letters and numbers only, one space between words, accents off.
fn plain(s: &str) -> String {
    fold(s).chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// How a name is looked up: "The Cure" and "Cure" are the same; a name with
/// no letters at all ("†††") goes as it is.
fn key(name: &str) -> String {
    let p = plain(name);
    match p.strip_prefix("the ") {
        _ if p.is_empty() => name.trim().to_string(),
        Some(rest) if !rest.is_empty() => rest.to_string(),
        _ => p,
    }
}

fn known() -> &'static HashMap<String, Styles> {
    static MAP: OnceLock<HashMap<String, Styles>> = OnceLock::new();
    MAP.get_or_init(|| {
        let mut m: HashMap<String, Styles> = HashMap::new();
        for (styles, names) in ARTISTS {
            for n in names.split(';') {
                let e = m.entry(key(n)).or_default();
                *e = e.and(Styles::of(styles));
            }
        }
        m
    })
}

/// The styles of a well-known artist (empty if not in the list). "X & Y",
/// "X, Y" and "X + Y" go by X, unless they're an act together.
pub fn of_artist(name: &str) -> Styles {
    if let Some(s) = known().get(&key(name)) {
        return *s;
    }
    let cut = [" & ", ", ", " + ", " x ", " × ", " feat", " with ", "/"].iter().filter_map(|c| name.find(c)).min();
    cut.and_then(|c| known().get(&key(&name[..c]))).copied().unwrap_or_default()
}

/// The styles a genre tag names, and whether they're only vague ones.
pub fn of_tag(tag: &str) -> (Styles, bool) {
    let mut out = Styles::default();
    // "Rap/Hip Hop; Pop" is three genres.
    for part in tag.split([';', ',', '/']) {
        let mut s = format!(" {} ", plain(part));
        for (words, styles) in TAGS {
            let w = format!(" {words} ");
            if s.contains(&w) {
                out = out.and(Styles::of(styles));
                s = s.replace(&w, "  ");
            }
        }
    }
    if !out.is_empty() {
        return (out, false);
    }
    let s = format!(" {} ", plain(tag));
    (VAGUE.iter().filter(|(w, _)| s.contains(&format!(" {w} "))).fold(out, |a, (_, n)| a.and(Styles::of(n))), true)
}

/// Every song's styles; empty where nothing tells.
pub fn of_songs(p: &Profile) -> Vec<Styles> {
    // Each name and tag is worked out once.
    let mut names: HashMap<&str, Styles> = HashMap::new();
    let mut tags: HashMap<&str, (Styles, bool)> = HashMap::new();
    for s in &p.songs {
        let n = crate::dj::main_artist(s.track);
        names.entry(n).or_insert_with(|| of_artist(n));
        tags.entry(&s.track.genre).or_insert_with(|| of_tag(&s.track.genre));
    }
    // For an artist not in the list: what most of their tagged songs are.
    let mut usual: HashMap<&str, Styles> = HashMap::new();
    for (k, a) in &p.artists {
        if !of_artist(&a.name).is_empty() {
            continue;
        }
        let mut votes = [0usize; STYLES.len()];
        let mut n = 0;
        for &i in &a.songs {
            let (s, vague) = tags[p.songs[i].track.genre.as_str()];
            if !s.is_empty() && !vague {
                n += 1;
                for (b, v) in votes.iter_mut().enumerate() {
                    *v += usize::from(s.0 & (1 << b) != 0);
                }
            }
        }
        let s = votes.iter().enumerate().filter(|(_, v)| **v * 3 > n && n > 0).fold(0u64, |x, (b, _)| x | 1 << b);
        usual.insert(k, Styles(s));
    }
    // Tags that tell something about a song even by a well-known artist.
    let telling = Styles::of("film score,classical,standards");
    (0..p.songs.len())
        .map(|i| {
            let t = p.songs[i].track;
            let k = p.artist_of(i);
            let (tag, vague) = tags[t.genre.as_str()];
            let a = names[crate::dj::main_artist(t)];
            if !a.is_empty() {
                let extra = Styles(tag.0 & telling.0);
                return if extra.is_empty() { a } else { a.and(extra) };
            }
            if !tag.is_empty() && !vague {
                return tag;
            }
            // "NOW Disco Classics", "Original Motion Picture Soundtrack".
            let album = || Some(of_tag(&t.album)).filter(|(s, vague)| !vague && !s.is_empty()).map(|x| x.0);
            usual.get(k.as_str()).copied().filter(|s| !s.is_empty()).or_else(album).unwrap_or(tag)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lists_use_real_styles() {
        assert!(STYLES.len() < 64);
        for (_, s) in TAGS.iter().chain(VAGUE) {
            assert_eq!(Styles::of(s).0.count_ones() as usize, s.split(',').count(), "{s}");
        }
        for (s, _) in ARTISTS {
            assert_eq!(Styles::of(s).0.count_ones() as usize, s.split(',').count(), "{s}");
        }
        for (s, _, _) in LEANS {
            assert!(!Styles::of(s).is_empty(), "{s}");
        }
    }

    #[test]
    fn tags_say_styles() {
        let tag = |s: &str| of_tag(s).0.names();
        assert_eq!(tag("Industrial Metal"), ["metal", "industrial"]);
        assert_eq!(tag("Rap/Hip Hop"), ["hip hop"]);
        assert_eq!(tag("Soul, Funk, R&B"), ["funk", "soul", "r&b"]);
        assert_eq!(tag("new wave, synth-pop"), ["new wave", "synth-pop"]);
        assert_eq!(tag("Films/Games; Film Scores"), ["film score"]);
        assert_eq!(tag("Progressive House"), ["house"]);
        assert_eq!(tag("Alternative-Rock"), ["alternative rock"]);
        assert!(of_tag("Pop, Rock").1 && of_tag("Rock").1);
        assert!(of_tag("Miscellaneous").0.is_empty() && of_tag("").0.is_empty());
    }

    #[test]
    fn artists_are_found_however_they_are_spelled() {
        assert!(of_artist("Jay\u{2010}Z").meets(Styles::of("hip hop")));
        assert!(of_artist("Björk").meets(Styles::of("electronic")));
        assert_eq!(of_artist("Cure"), of_artist("The Cure"));
        assert!(of_artist("Nobody In Particular").is_empty() && of_artist("").is_empty());
        assert_eq!(of_artist("Justice & Michael McDonald"), of_artist("Justice"));
        assert!(of_artist("Earth, Wind & Fire").meets(Styles::of("funk")));
        assert!(!of_artist("Spice Girls").meets(Styles::of("classic rock,alternative rock")));
        assert!(lean(of_artist("Fear Factory")).1 > 0.8 && lean(of_artist("Nick Drake")).1 < -0.3);
    }
}
