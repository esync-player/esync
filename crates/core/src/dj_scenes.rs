//! Scenes for the DJ's requests: what a mood or moment is made of, one part
//! for each set, so "snowy outside, warm inside" is a few different sets and
//! not the same one four times. Used where the DJ's writer isn't set up (it
//! plans its own, see [`crate::dj_ask::plan_system`]).

/// One side of a scene.
pub struct Part {
    pub title: &'static str,
    /// What the DJ says about it.
    pub say: &'static str,
    /// 0 sad, 1 happy.
    pub bright: f64,
    /// 0 calm, 1 intense.
    pub energy: f64,
    /// Styles that suit it.
    pub want: &'static str,
    /// Words that make a title fit even better.
    pub words: &'static str,
}

const fn p(title: &'static str, say: &'static str, bright: f64, energy: f64, want: &'static str, words: &'static str) -> Part {
    Part { title, say, bright, energy, want, words }
}

/// The parts of each mood, by the name `dj_ask` gives the mood.
pub const SCENES: &[(&str, &[Part])] = &[
    ("snowy", &[
        p("Snow coming down", "The snow's coming down and everything has gone quiet.", 0.5, 0.14, "ambient,classical,dream pop,folk", "snow,winter,frost,ice,white"),
        p("Frost on the window", "Look out through the frost for a while.", 0.42, 0.25, "dream pop,trip hop,indie,electronic", "winter,cold,snow,window,ice"),
        p("Footprints in the snow", "A slow walk through fresh snow.", 0.5, 0.33, "folk,indie,singer-songwriter,country", "snow,winter,walk,cold"),
    ]),
    ("cozy", &[
        p("By the fire", "Pull a chair up to the fire.", 0.62, 0.2, "folk,singer-songwriter,jazz,country", "fire,home,warm,ember"),
        p("Blankets and old records", "A blanket, a warm drink and some old records.", 0.66, 0.26, "soul,jazz,standards,blues", "home,love,candle"),
        p("Lamps down low", "Turn the big light off. The lamps will do.", 0.52, 0.22, "r&b,soul,trip hop,jazz", "night,light,candle"),
        p("Nowhere to be", "There's nowhere you need to be.", 0.7, 0.35, "singer-songwriter,folk,classic rock,soul", "home,easy,stay"),
    ]),
    ("rainy day", &[
        p("Rain on the glass", "Rain on the glass, and no hurry.", 0.35, 0.18, "jazz,ambient,trip hop,classical", "rain,storm,cloud,water"),
        p("Grey skies", "Grey skies suit some songs better than blue ones do.", 0.28, 0.32, "indie,dream pop,post-punk,singer-songwriter", "rain,grey,sky,cloud"),
        p("Under one umbrella", "Two people, one umbrella.", 0.5, 0.28, "soul,r&b,standards,folk", "rain,umbrella,storm"),
        p("Puddles and streetlights", "Streetlights in every puddle.", 0.35, 0.38, "trip hop,electronic,synth-pop,r&b", "rain,street,light,city"),
    ]),
    ("late night", &[
        p("After midnight", "It's after midnight, and the good songs come out.", 0.35, 0.25, "r&b,soul,trip hop,jazz", "night,midnight,moon"),
        p("City lights", "The city's still awake, just quieter.", 0.42, 0.42, "synth-pop,electronic,r&b,new wave", "city,light,neon,night"),
        p("Last one awake", "Everyone else has gone to bed.", 0.3, 0.18, "dream pop,ambient,singer-songwriter,trip hop", "sleep,awake,moon,star,dream"),
        p("Smoke and piano", "A small bar, a piano, last orders.", 0.42, 0.2, "jazz,blues,standards,soul", "night,smoke,blue"),
    ]),
    ("night drive", &[
        p("Pulling away", "Engine on, lights on, nobody else about.", 0.4, 0.45, "synth-pop,electronic,new wave,dream pop", "drive,night,car,road"),
        p("Neon in the mirror", "Neon in the mirror and an open lane ahead.", 0.42, 0.58, "synth-pop,electronic,post-punk,house", "neon,light,city,night"),
        p("Empty highway", "Nothing but white lines now.", 0.35, 0.4, "alternative rock,indie,classic rock,trip hop", "road,highway,drive,mile"),
        p("Nearly home", "Nearly home. Take the long way.", 0.5, 0.3, "r&b,soul,dream pop,electronic", "home,night,slow"),
    ]),
    ("mellow", &[
        p("Feet up", "Feet up. Nothing needs doing.", 0.65, 0.25, "soul,folk,singer-songwriter,classic rock", "easy,slow,sun"),
        p("Slow and smooth", "Smooth ones now, nice and slow.", 0.6, 0.28, "r&b,soul,jazz,trip hop", "slow,smooth,easy"),
        p("Drifting", "Let these drift past.", 0.55, 0.18, "dream pop,ambient,electronic,indie", "float,dream,drift,cloud"),
        p("Sun through the curtains", "A lazy one, with the sun through the curtains.", 0.72, 0.35, "indie,folk,reggae,singer-songwriter", "sun,morning,day"),
    ]),
    ("calm", &[
        p("Breathe out", "Breathe out. That's all you have to do.", 0.58, 0.1, "ambient,classical,folk,jazz", "breathe,quiet,still"),
        p("Still water", "Quiet songs, like still water.", 0.55, 0.15, "singer-songwriter,folk,dream pop,classical", "water,river,sea,still"),
        p("Soft voices", "Soft voices and not much else.", 0.62, 0.2, "soul,jazz,standards,singer-songwriter", "quiet,soft,gentle"),
    ]),
    ("unwinding", &[
        p("Put it down", "Whatever today was, put it down now.", 0.52, 0.28, "soul,r&b,singer-songwriter,trip hop", "easy,home,over"),
        p("Shoulders down", "Shoulders down. Slower ones from here.", 0.58, 0.18, "ambient,folk,jazz,dream pop", "breathe,slow,rest"),
        p("Better already", "See, that's better already.", 0.72, 0.3, "soul,folk,reggae,classic rock", "alright,better,good,easy"),
    ]),
    ("sleepy", &[
        p("Lights out", "Lights out. Stay as long as you like.", 0.5, 0.06, "ambient,classical,folk,dream pop", "sleep,dream,night,moon"),
        p("Almost asleep", "Quieter still.", 0.52, 0.04, "ambient,classical,jazz,singer-songwriter", "dream,sleep,lullaby,star"),
    ]),
    ("easy", &[
        p("Take it easy", "You've done enough. These ones do the work.", 0.62, 0.2, "soul,folk,singer-songwriter,jazz", "easy,rest,home"),
        p("Eyes half shut", "No need to do anything but listen.", 0.55, 0.14, "ambient,dream pop,trip hop,classical", "dream,slow,rest"),
    ]),
    ("sad", &[
        p("Let it out", "Sometimes you just need to let it out.", 0.15, 0.25, "singer-songwriter,soul,folk,pop", "cry,tears,sad,goodbye"),
        p("The empty room", "It gets quiet in here.", 0.15, 0.15, "classical,dream pop,trip hop,folk", "empty,gone,alone,without"),
        p("Sad guitars", "Nobody does sad like a guitar does.", 0.18, 0.36, "alternative rock,indie,country,blues", "hurt,blue,lost,rain"),
        p("A little light", "A little light coming in, right at the end.", 0.45, 0.32, "soul,indie,singer-songwriter,folk", "hope,light,tomorrow,better"),
    ]),
    ("heartbroken", &[
        p("The day it ended", "It still hurts. These people know.", 0.14, 0.26, "singer-songwriter,soul,r&b,country", "goodbye,heart,over,leave"),
        p("Nobody picks up", "Don't call them. Play this instead.", 0.2, 0.35, "r&b,pop,indie,alternative rock", "call,phone,miss,without"),
        p("Better off", "And here's the bit where you're better off.", 0.45, 0.6, "pop,soul,hip hop,alternative rock", "stronger,gone,better,survive"),
    ]),
    ("missing someone", &[
        p("An empty chair", "Some people leave an empty chair wherever you go.", 0.25, 0.2, "singer-songwriter,folk,soul,country", "miss,gone,without,wish"),
        p("Miles away", "Miles away, and still the first person you'd tell.", 0.32, 0.34, "indie,dream pop,r&b,alternative rock", "miles,far,distance,away,home"),
        p("Old photographs", "You kept the photographs. Of course you did.", 0.42, 0.3, "classic rock,soul,new wave,folk", "remember,photograph,yesterday,memory"),
        p("When you're back", "Until next time, then.", 0.6, 0.42, "soul,pop,indie,singer-songwriter", "again,home,back,together"),
    ]),
    ("bittersweet", &[
        p("Half a smile", "Happy and sad, at the same time.", 0.38, 0.3, "indie,singer-songwriter,folk,new wave", "yesterday,remember,used"),
        p("Last day of summer", "Like the last day of summer.", 0.42, 0.36, "dream pop,synth-pop,indie,classic rock", "summer,last,end"),
        p("What could've been", "Think about it for a minute, then let it go.", 0.3, 0.25, "soul,r&b,trip hop,singer-songwriter", "could,wish,if"),
    ]),
    ("lonely", &[
        p("Table for one", "Table for one.", 0.22, 0.2, "jazz,blues,singer-songwriter,standards", "alone,lonely,one"),
        p("Talking to the walls", "Good company, these songs.", 0.2, 0.28, "indie,dream pop,post-punk,trip hop", "alone,empty,nobody"),
        p("Someone's out there", "Somebody out there is playing this one too.", 0.42, 0.34, "soul,folk,synth-pop,indie", "someone,somebody,friend"),
    ]),
    ("gloomy", &[
        p("Low clouds", "Low clouds, and they're staying.", 0.12, 0.28, "post-punk,trip hop,dream pop,singer-songwriter", "cloud,grey,cold"),
        p("Heavy air", "Heavier air now.", 0.12, 0.45, "post-punk,alternative rock,industrial,electronic", "dark,heavy,fall"),
    ]),
    ("emotional", &[
        p("Straight from the heart", "No tricks in these, just feeling.", 0.32, 0.3, "soul,singer-songwriter,r&b,blues", "heart,soul,feel,love"),
        p("Big quiet songs", "Quiet songs about big things.", 0.3, 0.22, "folk,classical,indie,singer-songwriter", "life,time,love"),
        p("Let it swell", "And let this one swell.", 0.42, 0.5, "alternative rock,film score,indie,soul", "rise,higher,alive"),
    ]),
    ("moody", &[
        p("Shadows", "Shadows on the wall.", 0.25, 0.36, "trip hop,post-punk,dream pop,electronic", "shadow,dark,night"),
        p("Slow burn", "A slow burn, this set.", 0.28, 0.42, "r&b,alternative rock,trip hop,synth-pop", "burn,slow,fire"),
        p("Low and cinematic", "Close your eyes and there's a film in it.", 0.25, 0.3, "film score,ambient,electronic,dream pop", "night,ghost,black"),
    ]),
    ("dark", &[
        p("Lights go out", "Lights out. Don't look behind you.", 0.12, 0.4, "post-punk,trip hop,film score,ambient", "dark,ghost,night,shadow"),
        p("Something in the walls", "There's something in the walls.", 0.1, 0.6, "industrial,electronic,post-punk,synth-pop", "devil,ghost,blood,monster,witch"),
        p("Black leather", "Boots on, collar up.", 0.15, 0.72, "post-punk,industrial,metal,alternative rock", "black,dead,evil,night"),
    ]),
    ("nostalgic", &[
        p("Old mixtapes", "Somebody made you a tape with these on it.", 0.55, 0.45, "new wave,pop,alternative rock,r&b", "remember,yesterday,young,back"),
        p("The back seat", "Back seat, windows down, someone else's radio.", 0.58, 0.4, "classic rock,soul,country,singer-songwriter", "summer,days,used,time"),
        p("School disco", "You knew all the words then. You still do.", 0.7, 0.6, "pop,dance-pop,disco,synth-pop", "dance,young,forever"),
    ]),
    ("dreamy", &[
        p("Half asleep", "Half asleep and halfway up.", 0.5, 0.16, "dream pop,ambient,classical,electronic", "dream,sleep,cloud"),
        p("Floating", "Feet off the floor.", 0.55, 0.28, "dream pop,electronic,indie,trip hop", "float,sky,fly,air"),
        p("Another planet", "Further out now.", 0.5, 0.36, "synth-pop,electronic,ambient,classic rock", "space,star,moon,planet"),
    ]),
    ("space", &[
        p("Leaving the ground", "Three, two, one.", 0.55, 0.5, "electronic,synth-pop,film score,classic rock", "rocket,fly,sky,launch"),
        p("Weightless", "Nothing weighs anything up here.", 0.5, 0.14, "ambient,classical,dream pop,electronic", "space,float,star,moon"),
        p("Far side of the moon", "No signal on this side.", 0.35, 0.35, "trip hop,electronic,classic rock,ambient", "moon,dark,space,planet,star"),
    ]),
    ("neon city", &[
        p("Neon and rain", "Neon signs, wet streets, no names.", 0.32, 0.4, "synth-pop,trip hop,electronic,film score", "neon,rain,city,night,street"),
        p("Machines awake", "The machines are up all night too.", 0.25, 0.66, "industrial,electronic,house,synth-pop", "machine,robot,electric,wire"),
        p("Rooftop, 3 a.m.", "Up on the roof it's almost peaceful.", 0.38, 0.22, "ambient,dream pop,trip hop,electronic", "sky,city,light,above"),
        p("Chase scene", "Don't stop now, they've seen you.", 0.3, 0.82, "electronic,industrial,house,alternative rock", "run,chase,fast,escape"),
    ]),
    ("romantic", &[
        p("Candles", "Light the candles.", 0.62, 0.24, "soul,jazz,standards,r&b", "candle,love,night"),
        p("Slow dance", "There's room to dance in here, if you're slow about it.", 0.68, 0.28, "soul,standards,country,singer-songwriter", "dance,love,hold,arms"),
        p("Hands across the table", "Hands across the table.", 0.7, 0.36, "folk,indie,classic rock,singer-songwriter", "hand,heart,love,you"),
        p("Stay a while", "Nobody's leaving yet.", 0.55, 0.3, "r&b,trip hop,soul,dream pop", "stay,tonight,love"),
    ]),
    ("sultry", &[
        p("Closer", "Come a little closer.", 0.45, 0.34, "r&b,soul,trip hop,funk", "body,touch,close,love"),
        p("Dim the lights", "Dim the lights.", 0.42, 0.26, "r&b,trip hop,jazz,soul", "night,slow,skin"),
        p("Turn it up a little", "A bit more hips in this one.", 0.55, 0.52, "funk,r&b,latin,disco", "sexy,kiss,hot,dance"),
    ]),
    ("focused", &[
        p("Settle in", "Settle in. These won't get in your way.", 0.55, 0.22, "ambient,classical,electronic,jazz", "blue,quiet,light"),
        p("Steady hands", "A steady pulse to work to.", 0.55, 0.38, "electronic,trip hop,house,film score", "work,line,time"),
        p("Second wind", "A little lift to keep you going.", 0.62, 0.45, "electronic,funk,indie,jazz", "go,move,run"),
    ]),
    ("easygoing", &[
        p("Something in the pan", "Something good in the pan.", 0.72, 0.4, "soul,funk,jazz,latin", "sugar,honey,sweet,kitchen"),
        p("Pour another", "Pour another, there's time.", 0.68, 0.28, "jazz,standards,soul,r&b", "wine,red,sweet,love"),
        p("Good company", "Good company and no hurry.", 0.72, 0.42, "folk,classic rock,singer-songwriter,reggae", "friend,sun,good"),
        p("The plates can wait", "Leave the plates.", 0.66, 0.32, "r&b,trip hop,soul,jazz", "stay,night,slow"),
    ]),
    ("morning", &[
        p("First light", "First light. Easy does it.", 0.66, 0.24, "folk,classical,singer-songwriter,ambient", "morning,sun,dawn,light"),
        p("Kettle on", "Kettle on.", 0.75, 0.4, "soul,indie,folk,jazz", "morning,day,coffee,sun"),
        p("Out the door", "Shoes on, out the door.", 0.8, 0.58, "pop,new wave,funk,indie", "day,walk,go,today"),
    ]),
    ("wide-awake", &[
        p("Eyes open", "Eyes open. Here we go.", 0.72, 0.68, "new wave,alternative rock,funk,pop", "wake,alive,up,go"),
        p("Sing it out loud", "You know the words, so sing.", 0.8, 0.74, "classic rock,pop,hard rock,soul", "sing,shout,loud"),
        p("No slowing down", "No slowing down yet.", 0.66, 0.86, "house,hip hop,punk,electronic", "run,go,move,fast"),
        p("Window down", "Window down, cold air, loud chorus.", 0.72, 0.8, "alternative rock,punk,dance-pop,hard rock", "drive,wind,ride"),
    ]),
    ("hopeful", &[
        p("Clouds breaking up", "The clouds are breaking up.", 0.72, 0.4, "indie,folk,soul,singer-songwriter", "sun,light,sky,hope"),
        p("Head up", "Head up. You've got this.", 0.84, 0.56, "soul,pop,classic rock,indie", "rise,up,better,believe"),
        p("Wide open", "Wide open from here.", 0.82, 0.68, "indie,alternative rock,electronic,new wave", "alive,free,new,beautiful"),
    ]),
    ("happy", &[
        p("Big grin", "Try not to smile at this one.", 0.92, 0.6, "pop,soul,funk,new wave", "happy,smile,good,sunshine"),
        p("Clap along", "Clap along if you like.", 0.9, 0.68, "soul,disco,funk,classic rock", "clap,dance,joy,love"),
        p("Skipping down the street", "People may stare.", 0.88, 0.55, "indie,pop,reggae,folk", "day,sun,walk,street"),
    ]),
    ("feel-good", &[
        p("Good mood, turned up", "Good mood, turned up.", 0.86, 0.7, "pop,funk,soul,disco", "good,feel,fun"),
        p("Air guitar", "Air guitar is allowed.", 0.8, 0.76, "classic rock,new wave,alternative rock,hard rock", "rock,roll,play"),
        p("One more chorus", "One more big chorus.", 0.88, 0.74, "dance-pop,pop,synth-pop,indie", "again,sing,tonight"),
    ]),
    ("groovy", &[
        p("The bassline", "It's all about the bassline.", 0.72, 0.58, "funk,soul,disco,r&b", "groove,funk,bass"),
        p("Strut", "Walk like you mean it.", 0.72, 0.66, "funk,hip hop,disco,new wave", "strut,walk,bad"),
        p("Late in the groove", "Deeper in.", 0.62, 0.5, "house,jazz,soul,reggae", "groove,deep,move"),
    ]),
    ("sunny", &[
        p("Windows open", "Every window open.", 0.86, 0.55, "indie,pop,reggae,soul", "sun,summer,day,sky"),
        p("Sand and salt", "Sand in everything.", 0.88, 0.6, "reggae,latin,classic rock,pop", "beach,sea,ocean,wave,sun"),
        p("Golden hour", "The light's going gold.", 0.78, 0.44, "soul,dream pop,folk,electronic", "gold,sun,summer,evening"),
        p("Garden party", "Somebody lit the grill.", 0.88, 0.7, "funk,disco,hip hop,soul", "party,summer,dance"),
    ]),
    ("seaside", &[
        p("Tide coming in", "Listen to the tide for a bit.", 0.55, 0.2, "ambient,dream pop,folk,classical", "sea,ocean,wave,tide,water"),
        p("Harbor lights", "Lights coming on along the harbor.", 0.5, 0.32, "jazz,soul,folk,singer-songwriter", "sea,boat,sail,harbor,ship"),
        p("Salt in the air", "Salt in the air and sun on the water.", 0.8, 0.5, "reggae,latin,indie,classic rock", "sun,beach,ocean,wave"),
    ]),
    ("outdoors", &[
        p("Into the trees", "Into the trees.", 0.6, 0.26, "folk,ambient,classical,indie", "tree,wood,forest,mountain,river"),
        p("Long trail", "One foot, then the other.", 0.66, 0.42, "folk,country,classic rock,indie", "road,mountain,walk,wild"),
        p("Around the campfire", "Somebody always brings a guitar.", 0.68, 0.32, "folk,country,singer-songwriter,blues", "fire,star,night,home"),
    ]),
    ("freedom", &[
        p("Door closing behind you", "Hear that? That's the door closing behind you.", 0.72, 0.6, "soul,indie,classic rock,funk", "free,goodbye,gone,leave,walk"),
        p("Nobody's clock", "No alarm tomorrow.", 0.76, 0.42, "soul,folk,reggae,singer-songwriter", "free,easy,morning,time"),
        p("Loud in the car", "Windows up, volume up, sing.", 0.82, 0.78, "pop,alternative rock,new wave,dance-pop", "free,alive,loud,run"),
        p("What's next", "Anything you like, from here.", 0.8, 0.62, "indie,electronic,synth-pop,soul", "new,tomorrow,start,change"),
    ]),
    ("autumn", &[
        p("Leaves turning", "The leaves are turning.", 0.48, 0.24, "folk,jazz,singer-songwriter,classical", "autumn,leaves,fall,october,september,november"),
        p("Coat weather", "Coat weather at last.", 0.45, 0.36, "indie,trip hop,soul,new wave", "wind,cold,walk"),
        p("Early dark", "Dark by five.", 0.34, 0.3, "dream pop,post-punk,jazz,r&b", "dark,night,evening"),
    ]),
    ("road trip", &[
        p("Pulling out of the drive", "Bags in, belts on.", 0.75, 0.6, "classic rock,indie,new wave,pop", "road,drive,go,ride"),
        p("Open road", "Nothing in front but road.", 0.7, 0.68, "classic rock,country,alternative rock,hard rock", "road,highway,run,mile,free"),
        p("Sing with the windows down", "Everybody knows this one.", 0.84, 0.74, "pop,new wave,soul,dance-pop", "sing,summer,sun"),
        p("Diner stop", "Time for a coffee and a slice of pie.", 0.7, 0.45, "soul,country,folk,blues", "home,town,sweet"),
    ]),
    ("get-it-done", &[
        p("Sleeves up", "Sleeves up. It'll be done in no time.", 0.8, 0.68, "funk,soul,pop,new wave", "work,go,up"),
        p("Broom for a microphone", "The broom makes a good microphone.", 0.85, 0.76, "disco,dance-pop,pop,classic rock", "sing,dance,queen"),
        p("Shining", "Nearly there, and look at it shine.", 0.8, 0.7, "house,synth-pop,funk,hip hop", "shine,clean,bright"),
    ]),
    ("cooking", &[
        p("Chopping board", "Knives out, music up.", 0.76, 0.54, "funk,soul,latin,jazz", "sugar,spice,hot,butter"),
        p("On a low heat", "Turn it down and let it cook.", 0.66, 0.36, "jazz,r&b,soul,reggae", "slow,sweet,honey"),
        p("Taste this", "Here, taste this.", 0.78, 0.6, "disco,indie,pop,latin", "sweet,taste,good"),
    ]),
    ("party", &[
        p("Doors open", "Doors are open, coats on the bed.", 0.76, 0.72, "funk,disco,hip hop,pop", "party,tonight,start"),
        p("Floor's filling up", "The floor's filling up.", 0.8, 0.84, "dance-pop,house,disco,hip hop", "dance,floor,move"),
        p("Peak", "This is the one they came for.", 0.76, 0.93, "house,dance-pop,electronic,hip hop", "night,higher,up"),
        p("Everybody sings", "Everybody sings, nobody's in tune.", 0.86, 0.8, "pop,classic rock,new wave,dance-pop", "sing,love,forever"),
    ]),
    ("dancing", &[
        p("Mirror ball", "Mirror ball on.", 0.82, 0.76, "disco,funk,soul,pop", "dance,disco,night"),
        p("Hands up", "Hands up.", 0.74, 0.9, "house,electronic,dance-pop,k-pop", "hands,up,move"),
        p("Dirty dancing", "Lower, and slower.", 0.62, 0.7, "latin,r&b,hip hop,reggae", "body,shake,hips"),
    ]),
    ("exciting", &[
        p("Left turn", "You didn't see this one coming.", 0.68, 0.72, "new wave,electronic,funk,latin", "wild,crazy,strange"),
        p("Off the leash", "Off the leash now.", 0.7, 0.86, "punk,house,hip hop,alternative rock", "wild,run,fire"),
    ]),
    ("anthemic", &[
        p("Walk out music", "This is what you walk out to.", 0.62, 0.8, "hard rock,hip hop,classic rock,alternative rock", "king,champion,power,ready"),
        p("Fists in the air", "Fists in the air.", 0.7, 0.88, "hard rock,classic rock,punk,pop", "we,rise,fight,rock"),
        p("The whole stadium", "Picture the whole stadium singing it.", 0.76, 0.8, "alternative rock,pop,indie,new wave", "alive,glory,forever,heroes"),
    ]),
    ("high-energy", &[
        p("Kick the door in", "Straight in, no warm-up.", 0.6, 0.86, "alternative rock,hard rock,electronic,punk", "go,fire,run"),
        p("Faster", "Faster.", 0.6, 0.94, "punk,house,metal,electronic", "fast,speed,run"),
        p("All the way up", "All the way up.", 0.68, 0.9, "hip hop,dance-pop,house,hard rock", "up,power,high"),
    ]),
    ("workout", &[
        p("Warm-up", "Get the blood moving.", 0.62, 0.72, "hip hop,funk,electronic,pop", "move,ready,start"),
        p("Heavy sets", "Heavy ones. Don't drop it.", 0.42, 0.93, "metal,hard rock,hip hop,industrial", "power,iron,strong,break"),
        p("Last mile", "Last mile. Don't you dare stop.", 0.62, 0.95, "house,electronic,punk,dance-pop", "run,push,harder,stronger"),
        p("Second wind", "There it is, your second wind.", 0.68, 0.86, "alternative rock,dance-pop,hip hop,new wave", "alive,go,higher"),
    ]),
    ("motivating", &[
        p("Get up", "Get up. It's time.", 0.64, 0.76, "hip hop,soul,alternative rock,funk", "up,stand,ready"),
        p("Watch me", "Let them watch.", 0.6, 0.86, "hip hop,hard rock,dance-pop,electronic", "power,boss,win,run"),
        p("Finish it", "Finish what you started.", 0.68, 0.84, "classic rock,house,pop,punk", "win,never,stop,champion"),
    ]),
    ("intense", &[
        p("Teeth clenched", "Jaw tight. Here it comes.", 0.25, 0.82, "alternative rock,industrial,metal,post-punk", "break,burn,blood"),
        p("No way back", "No way back from here.", 0.3, 0.88, "metal,electronic,industrial,hard rock", "war,fight,end"),
        p("Bare nerves", "Raw, this one.", 0.25, 0.7, "hip hop,punk,alternative rock,blues", "raw,truth,pain"),
    ]),
    ("angry", &[
        p("Break something", "Break something. Not the speakers.", 0.12, 0.95, "metal,industrial,punk,hard rock", "break,hate,kill,rage"),
        p("Say it louder", "Say it louder.", 0.2, 0.9, "hip hop,punk,metal,alternative rock", "fight,enemy,war,shut"),
        p("Cold fury", "Quieter. Not calmer.", 0.12, 0.72, "industrial,post-punk,electronic,alternative rock", "cold,revenge,burn"),
    ]),
    ("heavy", &[
        p("Riffs", "Riffs, then more riffs.", 0.28, 0.9, "metal,hard rock,classic rock,alternative rock", "iron,black,thunder"),
        p("Steel and sparks", "Steel and sparks.", 0.18, 0.92, "industrial,metal,electronic", "machine,steel,burn"),
        p("Slow and crushing", "Slower. Much, much heavier.", 0.18, 0.78, "metal,industrial,alternative rock", "black,deep,down"),
    ]),
    ("slow", &[
        p("Just a voice and a guitar", "Just a voice and a guitar.", 0.45, 0.14, "folk,singer-songwriter,country,blues", "slow,home,alone"),
        p("The ballads", "The big slow ones.", 0.45, 0.26, "soul,pop,r&b,classic rock", "love,heart,always"),
        p("Piano, mostly", "Piano, mostly.", 0.45, 0.12, "classical,jazz,standards,singer-songwriter", "blue,night,time"),
    ]),
];

/// Parts for a journey from one mood to another, at every energy.
pub const STEPS: &[Part] = &[
    p("Easing in", "Easing in, nice and slow.", 0.5, 0.12, "folk,ambient,singer-songwriter,jazz", ""),
    p("Finding a rhythm", "Finding a rhythm now.", 0.55, 0.32, "soul,indie,trip hop,r&b", ""),
    p("Halfway", "Somewhere in the middle.", 0.58, 0.5, "new wave,indie,funk,electronic", ""),
    p("Picking up speed", "And here's where it changes gear.", 0.62, 0.68, "alternative rock,pop,synth-pop,hip hop", ""),
    p("Full power", "This is where we were going.", 0.62, 0.92, "hard rock,house,hip hop,electronic,punk", ""),
];

/// Moods that are only a feeling, with no place or weather in them: a long
/// show borrows from the ones closest to it.
pub const FEELINGS: &[&str] = &["calm", "mellow", "dreamy", "bittersweet", "lonely", "moody", "emotional", "hopeful", "happy", "feel-good", "groovy", "exciting", "anthemic", "high-energy", "motivating", "intense", "heavy", "dark"];

/// Parts that belong at the end of a scene.
pub const LAST: &[&str] = &["A little light", "Better off", "When you're back", "Better already", "Nearly home"];

/// The parts of a mood, by its name.
pub fn parts(mood: &str) -> &'static [Part] {
    SCENES.iter().find(|(n, _)| *n == mood).map_or(&[], |(_, v)| v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dj_style::Styles;

    #[test]
    fn parts_are_sound() {
        for x in SCENES.iter().flat_map(|(_, v)| v.iter()).chain(STEPS) {
            assert_eq!(Styles::of(x.want).0.count_ones() as usize, x.want.split(',').count(), "{}", x.title);
            assert!((0.0..=1.0).contains(&x.bright) && (0.0..=1.0).contains(&x.energy), "{}", x.title);
        }
        for t in LAST {
            assert!(SCENES.iter().any(|(_, v)| v.iter().any(|x| x.title == *t)), "{t}");
        }
        for (n, v) in SCENES {
            assert!(v.len() >= 2, "{n}");
        }
    }
}
