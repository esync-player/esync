//! The sides of each star sign, for the DJ's sign sets. A sign isn't one
//! mood: each set takes one side of it, and the DJ says which. How each side
//! sounds is in data/feels.tsv, under "sign/<sign>/<id>".

use crate::star_sign::Sign;

/// One side of a sign.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Side {
    pub id: &'static str,
    /// "The Velvet Devotee".
    pub name: &'static str,
    /// What the DJ says about it.
    pub say: &'static str,
}

const fn s(id: &'static str, name: &'static str, say: &'static str) -> Side {
    Side { id, name, say }
}

pub const fn sides(sign: Sign) -> &'static [Side] {
    match sign {
        Sign::Aries => const { &[
            s("trailblazer", "The Trailblazer", "First through the door, and no looking back."),
            s("optimist", "The Bright-Eyed Optimist", "Pure, unfiltered joy."),
            s("warrior", "The Bruised Warrior", "Charging ahead gets lonely sometimes."),
            s("spark", "The Restless Spark", "Sitting still was never an option."),
        ] },
        Sign::Taurus => const { &[
            s("epicurean", "The Epicurean", "Slow, rich and worth savouring."),
            s("anchor", "The Anchor", "Steady hands and quiet grit."),
            s("romantic", "The Patient Romantic", "Love that takes its time."),
            s("storm", "The Rare Storm", "Push a Taurus far enough, and here it comes."),
        ] },
        Sign::Gemini => const { &[
            s("talker", "The Conversationalist", "Quick, sparkling and never short of a comeback."),
            s("polymath", "The Polymath", "Five ideas at once, and all of them good."),
            s("overthinker", "The Two A.M. Overthinker", "The mind won't stop, so let it sing."),
            s("trickster", "The Trickster", "Never quite serious. Or is it?"),
        ] },
        Sign::Cancer => const { &[
            s("hearth", "The Hearth-Keeper", "Come in, there's always room at the table."),
            s("archivist", "The Archivist", "Remembers every word you said."),
            s("shell", "The Fierce Shell", "Soft inside. Careful with the outside."),
            s("intuitive", "The Intuitive", "Feels it before anyone says it."),
        ] },
        Sign::Leo => const { &[
            s("host", "The Radiant Host", "Lights the whole room up, and means it."),
            s("star", "The Showstopper", "Curtain up."),
            s("tender", "The Tender Lion", "Behind the mane, a big soft heart."),
            s("champion", "The Champion", "Loudest one cheering for you."),
        ] },
        Sign::Virgo => const { &[
            s("craft", "The Craftsperson", "Not a note out of place."),
            s("caretaker", "The Quiet Caretaker", "Love, in the small things."),
            s("critic", "The Dry Critic", "Misses nothing, and says so beautifully."),
            s("sensualist", "The Earthy Sensualist", "The list is done. Now, relax."),
        ] },
        Sign::Libra => const { &[
            s("curator", "The Curator", "Everything in its right, beautiful place."),
            s("charmer", "The Charmer", "Gets the whole room talking."),
            s("velvet", "The Steel in the Velvet", "Very polite. Very firm."),
            s("torn", "The Torn Romantic", "Two good options, and one heart."),
        ] },
        Sign::Scorpio => const { &[
            s("velvet", "The Velvet Devotee", "All-in tenderness, once somebody has earned it."),
            s("wit", "The Razor Wit", "Dry, sharp and quick to laugh at the mess."),
            s("phoenix", "The Phoenix", "Walking out of the fire lighter than you went in."),
            s("strategist", "The Quiet Strategist", "Three steps ahead, and not saying a word."),
            s("hedonist", "The Magnetic Hedonist", "Confident, playful, and very much in its body."),
            s("truth", "The Truth-Seeker", "No small talk. What's really going on?"),
            s("recluse", "The Cozy Recluse", "The drawbridge is up, and it's lovely in here."),
            s("protector", "The Ride-or-Die Protector", "The one who turns up when everyone else has gone."),
            s("shadow", "The Shadow Alchemist", "Looking the dark straight in the eye."),
            s("nostalgic", "The Nostalgic Romantic", "Everything that mattered is still in there."),
        ] },
        Sign::Sagittarius => const { &[
            s("road", "The Open Road", "Horizon first, plans later."),
            s("philosopher", "The Blunt Philosopher", "Honest to a fault, and usually right."),
            s("chaos", "The Chaos Optimist", "It all went wrong, and it's a great story."),
            s("seeker", "The Caged Seeker", "There has to be more out there."),
        ] },
        Sign::Capricorn => const { &[
            s("architect", "The Long-Game Architect", "Built slowly, built to last."),
            s("realist", "The Deadpan Realist", "No fluff. Some very dark jokes."),
            s("softie", "The Guarded Softie", "Stoic outside. Not so much inside."),
            s("unwinder", "The Late-Night Unwinder", "Work's done. Tie off."),
        ] },
        Sign::Aquarius => const { &[
            s("visionary", "The Visionary", "From about ten years ahead."),
            s("rebel", "The Humanitarian Rebel", "Better, for everybody."),
            s("analyst", "The Cool Analyst", "Feels it all, from a safe height."),
            s("offbeat", "The Offbeat Romantic", "Loves you in its own peculiar way."),
        ] },
        Sign::Pisces => const { &[
            s("dreamer", "The Technicolor Dreamer", "Eyes closed, colours on."),
            s("empath", "The Deep Empath", "Feels it with you."),
            s("trickster", "The Shape-Shifter", "You had it a second ago."),
            s("mystic", "The Quiet Mystic", "Turns the ache into something beautiful."),
        ] },
    }
}

impl Side {
    /// The name of its sound in the DJ's list of feels.
    pub fn feel(&self, sign: Sign) -> String {
        format!("sign/{}/{}", sign.id(), self.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_side_has_a_sound() {
        for sign in Sign::ALL {
            assert!(sides(sign).len() >= 4);
            for x in sides(sign) {
                assert!(crate::dj_feel::vector(&x.feel(sign)).is_some(), "{} {}", sign.name(), x.name);
            }
        }
        assert_eq!(sides(Sign::Scorpio).len(), 10);
    }
}
