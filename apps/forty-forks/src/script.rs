//! The story. Five days, read top to bottom; every jump goes down the page.

use crate::story::Cond::{Below, Has, Min, Not};
use crate::story::Fx::{self, Add, Set};
use crate::story::Node::{self, Choice, Do, End, Go, Her, If, Label, Night, Sys, Wait};
use crate::story::Opt;

/// Who she writes as on the away line and the card.
pub const NAME: &str = "Yasna";

// counters
/// People who said they would come.
pub const FOUND: u8 = 0;
/// Trouble she has made for herself with the roof.
pub const HEAT: u8 = 1;
/// Half days spent far from the building.
pub const SPENT: u8 = 2;

// flags
const BOOK: u8 = 0;
const ULLOA: u8 = 1;
const CUT: u8 = 2;
const UNION: u8 = 3;
const CALAMA: u8 = 4;
const GONE: u8 = 5;
const SET_ALL: u8 = 6;
const GIVE: u8 = 7;
const CARRY: u8 = 8;
const ELENI: u8 = 9;
const WONG: u8 = 10;
const BENITA: u8 = 11;
const FLOR: u8 = 12;
const ROSENDO: u8 = 13;
const POSTER: u8 = 14;
const SEALED: u8 = 15;
const YOLA: u8 = 16;
const GREEK: u8 = 17;
const E_LONG: u8 = 18;
const E_ONE: u8 = 19;
const E_STREET: u8 = 20;

pub const ENDINGS: [&str; 5] = ["The Long Table", "One Table", "A Door in the Street", "Forty Places", "After Friday"];

const fn o(text: &'static str, go: &'static str) -> Opt {
    Opt { text, go, fx: &[] }
}

const fn x(text: &'static str, go: &'static str, fx: &'static [Fx]) -> Opt {
    Opt { text, go, fx }
}

pub const SCRIPT: &[Node] = &[
    // Monday: the box
    Sys("Monday"),
    Her("You up? It's the same hour there as here, right? Abuela never believed that."),
    Her("I'm in her kitchen. There was a shoebox behind the rice. Forks. I counted forty."),
    Her("Nearly every handle has something scratched into it. An anchor. Three notches. Little squares like a chessboard."),
    Her("You remember the roof. Nobody up there had a language in common. This is how she knew whose plate was whose."),
    Her("There's a notice taped to the street door. They strip the building this week. Friday at three the machine comes."),
    Choice(&[o("I remember the anchor one", "d1a"), o("This Friday?", "d1b"), o("Why behind the rice?", "d1c")]),
    Label("d1a"),
    Her("It's the heavy one. Real silver, I think. Somebody carried it off a ship and left it with her."),
    Go("d1m"),
    Label("d1b"),
    Her("This Friday. It has a stamp and a signature. I read it twice in case it was meant for the building next door."),
    Go("d1m"),
    Label("d1c"),
    Her("Everything good was behind the rice. The sharp scissors were there too, and eleven thousand pesos."),
    Label("d1m"),
    Her("So I'm going to find these people. Whoever is left. Friday at one we eat on the roof, before the machine."),
    Her("I took the week off. I have four days, and you know how I am with lists. You be the list."),
    Choice(&[o("Ask the stalls downstairs", "d1s"), x("Look for her order book", "d1k", &[Set(BOOK)])]),
    Label("d1s"),
    Sys("Yasna went down to the stalls"),
    Wait(10),
    Her("Señora Mirta at the battery stall took one look. The chessboard is the Croatian shield. That's Don Vinko, she says."),
    Her("Hardware, the corner stall, forty years. She also told me I look thin and the roof door sticks. So that's the market covered."),
    Go("d1n"),
    Label("d1k"),
    Sys("Yasna is going through the drawers"),
    Wait(10),
    Her("Found it. Oilcloth cover, in with the dish towels. She drew every mark, and next to it what that person ate."),
    Her("No names. Chessboard: no onion. Anchor: two eggs on top. Hook: bread first, always. Forty people and what they wouldn't eat."),
    Label("d1n"),
    Her("Here's what I can tell apart. Chessboard. Anchor. A hook. A letter like a tent, Greek maybe. A Chinese character, four strokes."),
    Her("Then a cross with steps on its arms, and two lines with ties across, like a rail."),
    Her("Thirty-two more are notches and dots. And one has nothing on it at all."),
    Choice(&[o("Thirty-two is a lot", "d1p"), o("Seven is a start", "d1q")]),
    Label("d1p"),
    Her("Ships. It has to be. Crews that ate here twice a year and scratched a mark so she'd know them next time."),
    Go("d1r"),
    Label("d1q"),
    Her("Seven is a table. A small one, but she fed people on less."),
    Label("d1r"),
    Her("I'm going up to look at the roof."),
    Choice(&[o("Take the box with you", "d1ra"), o("Leave the box downstairs", "d1rb")]),
    Label("d1ra"),
    Her("It's under my arm. It rattles on every step, like a tambourine."),
    Go("d1rc"),
    Label("d1rb"),
    Her("On her bed, under a towel. I keep thinking somebody will walk in and want them."),
    Label("d1rc"),
    Sys("Yasna is on the stairs"),
    Wait(25),
    Her("Four flights. I counted eighty-one steps and I had to stop on the third landing. Don't tell anyone."),
    Her("The tables are still there. Six of them, bolted down so the wind wouldn't take them. The stove is gone."),
    Choice(&[o("Who takes a stove?", "d1x"), o("Did you sit down up there?", "d1y")]),
    Label("d1x"),
    Her("Somebody with a truck and three friends. It weighed more than I do. I hope it's feeding people somewhere."),
    Go("d1z"),
    Label("d1y"),
    Her("At the end table. The oilcloth is still tacked on underneath, you can feel the tacks with your knees."),
    Label("d1z"),
    Her("And there's a new padlock on the roof door. It wasn't locked, the chain was just hanging. But it's new."),
    Choice(&[o("Whose padlock?", "d1u"), o("Cook with no stove?", "d1v")]),
    Label("d1u"),
    Her("The demolition people, I guess. Their crew starts tomorrow. I'll find whoever has the key."),
    Go("d1w"),
    Label("d1v"),
    Her("I cook downstairs and carry it up. Eighty-one steps with a pot of beans. She did it with a bad hip."),
    Label("d1w"),
    Her("That's enough for one day. I'm going to lie down in her bed. It still smells like the cream she used."),
    Sys("Yasna is asleep"),
    Night,
    // Tuesday: the foreman, Don Vinko, one more mark
    Sys("Tuesday"),
    Her("The crew is here. Five men and a truck. They're taking the windows out of the second floor and stacking them like plates."),
    Choice(&[o("Did they see the forks?", "t0a"), o("Stay out of their way", "t0b")]),
    Label("t0a"),
    Her("No. The box is under her bed with a towel over it, like a cake."),
    Go("t0c"),
    Label("t0b"),
    Her("I'm on the landing with a coffee, being a neighbor."),
    Label("t0c"),
    If(Not(BOOK), "t0"),
    Her("I showed Mirta at the battery stall the chessboard fork. She says that's the Croatian shield, so that's Don Vinko."),
    Her("Hardware, the corner stall, forty years. She also says I look thin."),
    Label("t0"),
    Her("The foreman is called Ulloa. Big, quiet, eats sunflower seeds. He has the roof key on his belt, I saw it."),
    Choice(&[
        x("Tell him the truth", "t1a", &[Set(ULLOA)]),
        o("Watch him a day first", "t1b"),
        x("Cut the lock tonight", "t1c", &[Set(CUT), Add(HEAT, 1)]),
    ]),
    Label("t1a"),
    Sys("Yasna is talking to the foreman"),
    Wait(15),
    Her("I told him all of it. The forks, the roof, Friday at one. He chewed for a while."),
    Her("He said: I didn't hear any of that. Then he said the roof door will be open Friday until two, and after two the roof is his."),
    Her("He also said if the inspector asks, I'm his cousin."),
    Go("t1m"),
    Label("t1b"),
    Her("Fine. I'll watch him. You can tell a lot from how a man stacks windows."),
    Go("t1m"),
    Label("t1c"),
    Her("There's a bolt cutter in Don Vinko's old stall, I saw it through the grille. I'll do it after the crew leaves."),
    Her("Don't make that face. It's our roof until Friday."),
    Label("t1m"),
    Her("Going to find Don Vinko. Mirta says try the Croatian club, the old men play cards there before lunch."),
    Sys("Yasna is walking to the club"),
    Wait(45),
    Her("He's eighty-six. He looked at the fork for a long time and then put it in his shirt pocket like a pen."),
    Her("He says Abuela never once got his name right. She called him Binko. He answered to it for forty years."),
    Choice(&[o("Does he know she died?", "t2x"), o("What did she buy from him?", "t2y")]),
    Label("t2x"),
    Her("He knew. He was at the funeral, at the back. I didn't see him. I didn't see anyone that day."),
    Go("t2z"),
    Label("t2y"),
    Her("Nails, by weight. He says she bought exactly eleven a year and argued the price every time."),
    Label("t2z"),
    If(Not(BOOK), "t2n"),
    Her("I asked about the onion. It wasn't that he didn't like it. His wife could smell it on him. He laughed until he coughed."),
    Label("t2n"),
    Her("He wants to come. But his knees are finished and it's eighty-one steps. His grandson Dusan was there and said nothing."),
    Choice(&[x("Ask Dusan to carry him", "t2a", &[Add(FOUND, 1), Set(CARRY)]), o("Don't make him climb", "t2b")]),
    Label("t2a"),
    Her("Dusan says he carried a washing machine up five floors last month. Don Vinko says he is lighter and better company."),
    Go("t2m"),
    Label("t2b"),
    Her("I told him to stay home. He nodded like I'd said something about the weather. He kept the fork. I let him."),
    Label("t2m"),
    Her("Two marks left for today and I only have legs for one. The Greek letter or the Chinese character."),
    Choice(&[x("The Greek letter", "t3g", &[Set(GREEK)]), o("The Chinese character", "t3c")]),
    Label("t3g"),
    Sys("Yasna is asking at the bakery"),
    Wait(150),
    Her("The bakery on the corner knew. The tent is a lambda. L for Lefteris, who sold rope and paint to the ships. He died in the winter."),
    Her("His wife is Señora Eleni. Third floor across from the plaza, a canary, plastic covers on the armchairs."),
    Her("She held the fork and didn't say anything, and then she asked if I'd eaten. I ate. You don't say no in that apartment."),
    Her("She says she won't climb to a roof to eat with strangers. She says the fork should stay with her now."),
    Choice(&[o("Let her keep it", "t3g1"), x("Ask her to use it once", "t3g2", &[Add(FOUND, 1), Set(ELENI)])]),
    Label("t3g1"),
    Her("I left it on her table next to the canary. On the stairs I wanted to go back for it. I didn't."),
    Go("t3m"),
    Label("t3g2"),
    Her("I said: one lunch with his fork, and then it's yours for good. She said she'd think. Then she asked what time."),
    Go("t3m"),
    Label("t3c"),
    Sys("Yasna is on the bus"),
    Wait(150),
    Her("There's a restaurant near the fish terminal with the same character painted on the window. I stood there holding a fork up to the glass."),
    Her("A kid came out, maybe nineteen, Matías. He says it's only their name. Wong. His grandfather had the dry goods store by the market."),
    Her("Don Alfonso Wong is ninety and was asleep in a chair by the register with the TV on. They woke him for me. I apologized to everyone in the room."),
    Her("He turned the fork over and said one word. Matías says it means soup. Then he went back to sleep."),
    Choice(&[
        x("Invite the whole family", "t3c1", &[Add(FOUND, 2), Set(WONG)]),
        x("Only Don Alfonso", "t3c2", &[Add(FOUND, 1), Set(WONG)]),
    ]),
    Label("t3c1"),
    Her("Matías counted on his fingers. Six, if his aunt closes early. He asked if they should bring anything and I said chairs."),
    Go("t3m"),
    Label("t3c2"),
    Her("Matías will bring him in the delivery van. He asked three times whether there's a railing."),
    Label("t3m"),
    If(Has(CUT), "t4c"),
    Her("The crew left. Ulloa locked the roof door, checked it twice and nodded at me. I'm choosing to take that well."),
    Go("t4m"),
    Label("t4c"),
    Sys("Yasna is waiting for the crew to leave"),
    Wait(30),
    Her("Done. The bolt cutter is heavier than it looks. I put my own padlock on, the one from her bicycle, so it looks locked."),
    Her("My hands are shaking a little. Don't say anything."),
    Label("t4m"),
    Her("Mirta sold me batteries I didn't need and told me an inspector from the city is coming Thursday. She hears everything."),
    Choice(&[o("How many are coming?", "t5a"), o("Go to sleep, Yasna", "t5b")]),
    Label("t5a"),
    If(Min(FOUND, 2), "t5a2"),
    If(Min(FOUND, 1), "t5a1"),
    Her("Counting honestly? Nobody yet. Forty forks and me."),
    Go("t5m"),
    Label("t5a1"),
    Her("One. One yes. She started with less."),
    Go("t5m"),
    Label("t5a2"),
    Her("More than this morning. I'm not saying the number out loud. It's bad luck."),
    Go("t5m"),
    Label("t5b"),
    Her("I'm going. I washed the seven good forks first. I don't know why. They weren't dirty."),
    Label("t5m"),
    Her("Tomorrow, the port."),
    Sys("Yasna is asleep"),
    Night,
    // Wednesday: the hook or the rail, the anchor, the stepped cross
    Sys("Wednesday"),
    Her("Bad sleep. A window frame landing in a truck bed is a very specific sound."),
    Choice(&[o("Did you eat?", "w0a"), o("How are the stairs?", "w0b")]),
    Label("w0a"),
    Her("Bread and the last of her quince jam. Yes, mother."),
    Go("w0m"),
    Label("w0b"),
    Her("A hundred and sixty-two steps so far today. I went up to check the tables. Don't start."),
    Label("w0m"),
    Her("Today: the hook or the rail. The hook is a docker, has to be. The rail is the Bolivia train, the old men who worked it."),
    Her("The union hall is ten minutes from here. The railway men live up the hill, two buses, and I'd lose the afternoon."),
    Choice(&[o("The union hall", "w1u"), x("Up the hill", "w1h", &[Add(SPENT, 1)])]),
    Label("w1u"),
    Sys("Yasna is at the union hall"),
    Wait(60),
    Her("There's a man at a desk under a photo of a crane. I put the hook fork on his blotter and he said: Rosendo. Like it was a file."),
    Her("Rosendo Pizarro, crane operator, retired, comes in Wednesdays for dominoes. So I waited. He walked in with his own cushion."),
    If(Not(BOOK), "w1n"),
    Her("Bread first, always. I said it to him and he put his hand flat on the table. She'd slap his wrist if he touched the stew first."),
    Label("w1n"),
    Her("He's in. And the man at the desk says he can announce it at the shift change. Half the old gang ate on that roof."),
    Her("That could be twenty dockers on a condemned roof, though."),
    Choice(&[
        x("Let him announce it", "w1a", &[Add(FOUND, 3), Add(HEAT, 1), Set(UNION), Set(ROSENDO)]),
        x("Only Rosendo", "w1b", &[Add(FOUND, 1), Set(ROSENDO)]),
    ]),
    Label("w1a"),
    Her("He wrote it on the board in chalk. ROOF. FRIDAY. 1. HILDA'S. Somebody had drawn a fork next to it before I got to the door."),
    Go("w1m"),
    Label("w1b"),
    Her("I said just him. The desk man shrugged. Rosendo says he'll come early to check the tables. He doesn't trust bolts he didn't tighten."),
    Go("w1m"),
    Label("w1h"),
    Sys("Yasna is on the second bus"),
    Wait(120),
    Her("The streets up here have no names on the corners, you ask at the shop. I asked for railway men and the woman pointed at a blue door."),
    Her("Don Florencio. Thirty-one years on the Bolivia line. He's from Ollagüe, up where the train crosses. He says very little and all of it is useful."),
    Her("He knew the fork before I had it out of the bag. He scratched the rail into it with a nail his first week, he says."),
    Her("He gave me tea and showed me a photo. Abuela on the roof with a ladle, looking at the camera like it owed her money."),
    Her("He'll come. He says he'll walk down. I said it's far, and he looked at me the way you look at a child."),
    Do(Add(FOUND, 1)),
    Do(Set(FLOR)),
    Label("w1m"),
    Her("Something else. A man stopped me outside the building. He'd heard about the forks. He says the anchor one is his."),
    Her("Sixty or so, good shoes. He says he was a ship's cook and left it with her years ago. He knew it was heavy. He knew it was silver."),
    If(Has(BOOK), "w2k"),
    Choice(&[x("Give it to him", "w2g", &[Set(GONE)]), o("Tell him: Friday, the roof", "w2f")]),
    Label("w2k"),
    Choice(&[o("Ask what he ate here", "w2q"), x("Give it to him", "w2g", &[Set(GONE)])]),
    Label("w2q"),
    Her("I asked what she used to put on his plate. He said fish. Fried fish, every time."),
    Her("The book says anchor: two eggs on top. I told him to come Friday anyway, there will be food. He won't come."),
    Go("w2m"),
    Label("w2g"),
    Her("He put it in his jacket and thanked me twice. He walked fast for a man his age."),
    Her("Mirta saw the whole thing from her stall. She didn't say a word, which from Mirta is a paragraph."),
    Go("w2m"),
    Label("w2f"),
    Her("I said if it's his he can eat with it Friday at one. He said he's busy Friday. He said it twice."),
    Her("So now I don't know. Maybe he's only busy. I put the anchor one at the bottom of the box."),
    Label("w2m"),
    Sys("Yasna is buying beans"),
    Wait(40),
    Her("Two kilos of beans, and the man asked who died. People buy two kilos for one reason, apparently."),
    Choice(&[o("What did you tell him?", "w2x"), o("Buy the good bread too", "w2y")]),
    Label("w2x"),
    Her("That nobody died this week. He gave me the discount anyway."),
    Go("w2z"),
    Label("w2y"),
    Her("Friday morning. She never bought bread a day ahead and I'm not starting."),
    Label("w2z"),
    Her("The cross with the steps. Mirta says that's Señora Benita, lemons and herbs by the stairs for thirty years. Aymara, from the high villages."),
    Her("She lives in Calama now with her daughter. Three hours on the bus each way. Her niece has a stall here and a phone."),
    Her("If I go to Calama, that's all of Thursday. And Thursday is the cooking and the roof and everything else."),
    If(Below(SPENT, 1), "w3c"),
    Her("And I already gave this afternoon to the hill."),
    Label("w3c"),
    Choice(&[x("Go to Calama Thursday", "w3a", &[Set(CALAMA), Add(SPENT, 2)]), o("Ask the niece", "w3n")]),
    Label("w3a"),
    Her("Then I go. First bus out. I'll soak the beans tonight and pray."),
    Go("w3m"),
    Label("w3n"),
    Sys("Yasna is looking for the niece"),
    Wait(45),
    Her("The niece is Yola. She sells phone cases now. She says her aunt has never liked the telephone, but she's going up on the bus tomorrow."),
    Her("She can take a message. Or she can take the fork."),
    Choice(&[x("Send the fork with her", "w3n1", &[Set(YOLA)]), o("Send a photo, keep the fork", "w3n2")]),
    Label("w3n1"),
    Her("I wrapped it in one of Abuela's dish towels and gave it to a woman I met eleven minutes ago. Tell me that was right."),
    Go("w3m"),
    Label("w3n2"),
    Her("I took the photo on the oilcloth so she'd know the table. Yola says her aunt doesn't really look at phones. We'll see."),
    Label("w3m"),
    If(Has(CUT), "w4c"),
    If(Has(ULLOA), "w4u"),
    Her("Ulloa caught me looking at the roof door again. He said: you want something, or you want to keep looking?"),
    Choice(&[x("Tell him everything", "w4a", &[Set(ULLOA)]), x("Say you left a plant there", "w4b", &[Add(HEAT, 1)])]),
    Label("w4a"),
    Her("So I told him. He listened with his whole face. He says Friday the door is open until two, and after two the roof is his."),
    Her("And he never heard any of it from me."),
    Go("w4m"),
    Label("w4b"),
    Her("He let me up for five minutes with one of his men behind me. There's no plant. He knows there's no plant."),
    Her("Now he watches me like a pot about to boil over."),
    Go("w4m"),
    Label("w4c"),
    Her("Ulloa found my bicycle padlock on his door this morning. He held it up and looked around the yard. I got very interested in a wall."),
    Her("He hasn't said anything. He put a new one on. A bigger one."),
    Choice(&[x("Go and own up", "w4c1", &[Set(ULLOA)]), o("Stay out of his way", "w4c2")]),
    Label("w4c1"),
    Her("I gave him the cut lock back and paid for it. He took the money, which I respect."),
    Her("He says Friday until two, if nothing else happens. He said that part slowly."),
    Go("w4m"),
    Label("w4c2"),
    Her("I'm staying small. If he doesn't ask, I didn't do it."),
    Go("w4m"),
    Label("w4u"),
    Her("Ulloa nodded at me today. First time. One of his men carried my shopping up to her door and wouldn't take anything for it."),
    Label("w4m"),
    Her("Beans are soaking. Two kilos. If nobody comes I'll be eating porotos until March."),
    Choice(&[o("Two kilos is plenty", "w5a"), o("Soak more", "w5b")]),
    Label("w5a"),
    Her("She'd have said that. Then she'd have soaked a third kilo behind your back."),
    Go("w5m"),
    Label("w5b"),
    Her("That's what she'd do. There's no third pot, though. I'd have to borrow one from Mirta and then Mirta comes with the pot."),
    Label("w5m"),
    Sys("Yasna is asleep"),
    Night,
    // Thursday: the inspector, the last errand, the pot
    Sys("Thursday"),
    If(Has(CALAMA), "h_cal"),
    Her("The inspector came early. Clipboard, a yellow vest that still has the fold lines in it. He walked the whole building with Ulloa."),
    If(Min(HEAT, 2), "h1hot"),
    If(Has(ULLOA), "h1ok"),
    Her("He asked who I was. Ulloa said: a neighbor. He said it flat, like he was still deciding something about me."),
    Go("h1m"),
    Label("h1hot"),
    Her("He's heard there's a party planned on a condemned roof. That's the word he used. Ulloa answered him in four words and didn't look at me."),
    Go("h1m"),
    Label("h1ok"),
    Her("He asked who I was and Ulloa said: my cousin. Without blinking. I nearly said hello, cousin."),
    Label("h1m"),
    Choice(&[o("What did he write down?", "h1x"), o("Keep away from him", "h1y")]),
    Label("h1x"),
    Her("I couldn't see. He writes small and holds the clipboard against his chest, like a hand of cards."),
    Go("h1z"),
    Label("h1y"),
    Her("I stayed in the kitchen with the door open and the radio on, like a person with nothing to hide."),
    Label("h1z"),
    Her("I have the morning. I can go after the mark I skipped on Tuesday, or put the other thirty-two where people can see them. Not both. Or neither."),
    Choice(&[o("Go after the skipped one", "h2s"), o("Put the marks up", "h2p"), o("Stay with the pot", "h2n")]),
    Label("h2n"),
    Her("Then I cook and I wait. That's what she did most days. People came or they didn't, and the pot went on either way."),
    Go("h3"),
    Label("h2s"),
    If(Has(GREEK), "h2l"),
    Sys("Yasna is asking at the bakery"),
    Wait(75),
    Her("The tent is a lambda. L for Lefteris, ship supplies, rope and paint. He died in the winter. His wife Eleni lives across from the plaza."),
    Her("She fed me before she'd talk. Then she held the fork in both hands and said she won't climb a roof to eat with strangers."),
    Her("But she asked what time. And whether there would be oregano. I'm putting her down as coming."),
    Do(Add(FOUND, 1)),
    Do(Set(ELENI)),
    Go("h3"),
    Label("h2l"),
    Sys("Yasna is on the bus"),
    Wait(75),
    Her("Same character on a restaurant window by the fish terminal. It's only the family name. Wong. The grandfather had the dry goods store."),
    Her("Don Alfonso is ninety. They woke him and he turned the fork over and said one word. His grandson says it means soup."),
    Her("The grandson is bringing him in the delivery van. He asked three times whether there's a railing."),
    Do(Add(FOUND, 1)),
    Do(Set(WONG)),
    Go("h3"),
    Label("h2p"),
    Her("I drew all thirty-two on butcher paper. Notches, dots, the one that might be a bird. Mirta will tape it in her window."),
    Her("The question is what I write under it."),
    Choice(&[
        x("Roof, Friday, 1", "h2p1", &[Add(FOUND, 2), Add(HEAT, 1), Set(POSTER)]),
        x("Ask at the battery stall", "h2p2", &[Add(FOUND, 1), Set(POSTER)]),
    ]),
    Label("h2p1"),
    Sys("The paper is in the window"),
    Wait(60),
    Her("Two already. A woman whose father was a ship's carpenter knew his five dots. A taxi driver says the bird is a pelican and it's his uncle's."),
    Her("Also one of Ulloa's men read it for a long time and then went to find Ulloa."),
    Go("h3"),
    Label("h2p2"),
    Sys("The paper is in the window"),
    Wait(60),
    Her("One so far. A woman whose father was a ship's carpenter. She touched the five dots on the paper before she said anything."),
    Her("Mirta told her the hour quietly, like a price."),
    Label("h3"),
    Her("Beans are on. Abuela's pot, the dented one. The whole stairwell smells like 1995."),
    Sys("Yasna is cooking"),
    Wait(120),
    Go("h4"),
    Label("h_cal"),
    Her("On the first bus. Desert on both sides and a man next to me eating a whole chicken."),
    Choice(&[o("Did you bring the fork?", "hc1"), o("Sleep on the bus", "hc2")]),
    Label("hc1"),
    Her("In my jacket, in a sock. I've checked it four times. The man with the chicken thinks I have a gun."),
    Go("hc3"),
    Label("hc2"),
    Her("I can't. The chicken has a smell and the window has a rattle and they're taking turns."),
    Label("hc3"),
    Sys("Yasna is on the bus to Calama"),
    Wait(180),
    Her("Calama. Her daughter's house is behind a tire shop. Señora Benita was in the yard tying herbs into bundles, same as by the stairs."),
    Her("I held out the fork and she said our grandmother's name. Only that. Hilda. Then she made me sit down."),
    Choice(&[o("What did she give you?", "hc4"), o("Does she remember us?", "hc5")]),
    Label("hc4"),
    Her("Tea, bread, a boiled egg, and a look when I left half the egg."),
    Go("hc6"),
    Label("hc5"),
    Her("She remembers you stole lemons. She says you were bad at it."),
    Label("hc6"),
    Her("She says the steps on the cross are the mountain. Abuela thought it was a staircase and never asked."),
    If(Min(SPENT, 3), "h_late"),
    Her("She's coming. Her daughter drives a truck for the mine and has Friday off. They'll drive me down this evening and stay over."),
    Do(Add(FOUND, 2)),
    Do(Set(BENITA)),
    Sys("Yasna is on the road back"),
    Wait(150),
    Her("Home. Late. The inspector was here all day, Mirta says. The beans soaked a day and a half. I'm cooking them now, so nobody sleeps."),
    Label("h4"),
    Her("I laid them all out on her bed. Even with everyone who said yes, most of these belong to nobody I'll ever find."),
    Her("Ships that don't call here anymore. Men who would be a hundred. What do you do with a fork nobody is coming back for?"),
    Choice(&[
        x("Set all forty anyway", "h4a", &[Set(SET_ALL)]),
        x("Give them to a kitchen", "h4b", &[Set(GIVE)]),
        o("Keep them in the box", "h4c"),
    ]),
    Label("h4a"),
    Her("Forty places. It's going to look like a wedding nobody came to. I like it."),
    Go("h5"),
    Label("h4b"),
    Her("The dockers' canteen still feeds two hundred a day off bent aluminum. They'd get used. Half would walk off in lunch boxes. Fine."),
    Go("h5"),
    Label("h4c"),
    Her("Back behind the rice, then. Wherever I end up keeping rice."),
    Label("h5"),
    If(Not(YOLA), "h5n"),
    Her("Yola called from Calama. Her aunt knew the dish towel before she saw the fork. She's coming down on the morning bus with her daughter."),
    Do(Add(FOUND, 2)),
    Do(Set(BENITA)),
    Label("h5n"),
    Sys("Yasna is washing up"),
    Wait(45),
    If(Min(HEAT, 2), "h6x"),
    If(Not(ULLOA), "h6x"),
    Her("Ulloa came up to the apartment door. First time. He says the roof is swept and his men checked the table bolts."),
    Her("Until two, he says. He took a bowl of beans and ate it standing up."),
    Go("h6m"),
    Label("h6x"),
    Her("Ulloa came up to the apartment door. The inspector signed a paper today and the roof door is welded shut. I went up and touched the seam."),
    Her("He says he's sorry, and I think he is. He says the street out front is public and nobody signed anything about the street."),
    Do(Set(SEALED)),
    Label("h6m"),
    Choice(&[o("Are you scared?", "h7a"), o("How do the beans taste?", "h7b")]),
    Label("h7a"),
    Her("Of nobody coming, yes. Of everybody coming, also yes."),
    Go("h7m"),
    Label("h7b"),
    Her("Like hers, with something missing. I've tasted it nine times and I can't find what."),
    Label("h7m"),
    Her("I'm going to bed before I think of anything else to be afraid of."),
    Sys("Yasna is asleep"),
    Night,
    // Friday
    Sys("Friday"),
    Her("Up before the crew. Second pot going. I fried the bread she used to fry. The first batch I burned and ate so nobody would know."),
    Choice(&[o("What are you wearing?", "f0a"), o("Did you sleep?", "f0b")]),
    Label("f0a"),
    Her("Her apron. The one with the burned pocket."),
    Go("f0m"),
    Label("f0b"),
    Her("Three hours. I dreamed I was counting forks and kept getting forty-one."),
    Label("f0m"),
    Sys("Yasna is cooking"),
    Wait(90),
    If(Has(SEALED), "f_st"),
    Her("Ulloa unlocked the roof and stood there holding the door like a doorman. His men carried the pots up. I didn't ask them to."),
    Sys("Yasna is setting the tables"),
    Wait(75),
    If(Has(SET_ALL), "f1s"),
    Her("Tables wiped. Her oilcloth on the big one. A fork at every place somebody promised to fill."),
    Go("f1m"),
    Label("f1s"),
    Her("Forty places. I ran out of plates at twenty-six, so the rest are a fork on a paper napkin with a stone on it for the wind."),
    Label("f1m"),
    Her("Twenty minutes to go. Nobody yet. I keep walking to the edge and looking down at the street."),
    Choice(&[o("They'll come", "f2a"), o("What can you see?", "f2b")]),
    Label("f2a"),
    Her("You always say that."),
    Go("f2m"),
    Label("f2b"),
    Her("The port. Two ships at the dock, the cranes. The same thing she looked at for forty years while the rice boiled."),
    Label("f2m"),
    Sys("Yasna is waiting on the roof"),
    Wait(30),
    Go("arrive"),
    Label("f_st"),
    Her("So, the street. Mirta lent two folding tables, and the stall next door gave me sawhorses and a door. A real door. It's a good table."),
    Her("Ulloa's men moved their truck so we'd have the shade. Nobody asked them to."),
    Sys("Yasna is setting up in the street"),
    Wait(75),
    If(Has(SET_ALL), "s1s"),
    Her("Forks out for everyone who promised. Pots on the curb with towels around them. A bus slowed down to look."),
    Go("s1m"),
    Label("s1s"),
    Her("Forty forks down the middle of a door on two sawhorses. Pots on the curb with towels around them. A bus slowed down to look."),
    Label("s1m"),
    Her("Twenty minutes to go. Nobody yet. I keep looking up at the roof. You can see the tables from here if you know where to look."),
    Choice(&[o("They'll come", "s2a"), o("Is the street strange?", "s2b")]),
    Label("s2a"),
    Her("You always say that."),
    Go("s2m"),
    Label("s2b"),
    Her("It's loud and it smells like diesel. She'd have hated it for ten minutes and then started serving."),
    Label("s2m"),
    Sys("Yasna is waiting in the street"),
    Wait(30),
    Label("arrive"),
    Her("Somebody's coming. I can hear it before I can see it."),
    If(Not(UNION), "a1"),
    Her("The dockers came in a block, eleven of them, loud from two streets away. Rosendo in front with his cushion and a wrench."),
    Go("a2"),
    Label("a1"),
    If(Not(ROSENDO), "a2"),
    Her("Rosendo came early with his cushion and a wrench. He checked every table leg before he would sit."),
    Label("a2"),
    If(Not(CARRY), "a3"),
    Her("Don Vinko arrived on Dusan's back like a sack of cement, waving the whole way, like it was a parade."),
    Label("a3"),
    If(Not(WONG), "a4"),
    Her("The Wongs brought their own pot. Don Alfonso looked into mine, then into his, and said the one word again."),
    Label("a4"),
    If(Not(BENITA), "a5"),
    Her("Señora Benita put a bundle of herbs in the middle of the table before she'd sit. She looked at every face first."),
    Label("a5"),
    If(Not(ELENI), "a6"),
    Her("Señora Eleni came. Black dress, his fork wrapped in a napkin in her purse. She asked for the seat facing the water and nobody argued."),
    Label("a6"),
    If(Not(FLOR), "a7"),
    Her("Don Florencio walked down from the hill. Two hours. He won't sit until I sit."),
    Label("a7"),
    If(Not(POSTER), "a8"),
    Her("The carpenter's daughter found the five dots and sat down in front of them with her hands in her lap."),
    Label("a8"),
    If(Below(FOUND, 2), "e_alone"),
    If(Has(SEALED), "e_street"),
    If(Min(FOUND, 7), "e_long"),
    // one table on the roof
    Her("That's everyone. We pushed two tables together and then apart again, because it looked sad. One table is right."),
    Her("It's quiet. People with no language in common, eating. She used to walk around with the pot and tap your shoulder. I'm doing that. It works."),
    Sys("Yasna is eating"),
    Wait(45),
    Her("Ulloa came up at two and stood at the door. I held up a plate. He shook his head, then came and took it and ate by the wall."),
    Do(Set(E_ONE)),
    Go("epi"),
    Label("e_long"),
    Her("I can't write, I'm serving. Six tables. People are finding their marks and shouting. Somebody is crying and somebody is telling him to pass the bread."),
    Sys("Yasna is serving"),
    Wait(45),
    Her("Ulloa came up at two. He looked at his watch, then at the tables, and sat down on a bucket. Somebody handed him the three notches. He ate with it."),
    Do(Set(E_LONG)),
    Go("epi"),
    Label("e_street"),
    Her("It's working. People are sitting at a door in the middle of the street eating beans. A man got off a bus because he smelled the bread, I swear."),
    Her("The crew is eating too. Ulloa has his plate in one hand and is waving a delivery truck around us with the other."),
    Sys("Yasna is serving"),
    Wait(45),
    Her("At three he put his helmet on. Everyone stood up without being asked and carried the tables to the curb."),
    Do(Set(E_STREET)),
    Go("epi"),
    Label("e_alone"),
    Her("Half an hour past. That's everybody. I have a pot that feeds thirty."),
    Her("I set the places anyway. All of them straight, the way she did it, with the side of her hand."),
    Sys("Yasna is eating"),
    Wait(45),
    Her("At two Ulloa looked at the pot and whistled for his men. Five of them and me. They ate everything. One asked for the recipe and I lied about the cumin."),
    Label("epi"),
    If(Not(GONE), "ep1"),
    Her("Mirta says the man with the good shoes was at the pawn window yesterday. So the anchor is gone. It bothers me less than I thought it would."),
    Label("ep1"),
    If(Has(SET_ALL), "ep_s"),
    If(Has(GIVE), "ep_g"),
    Her("The forks nobody claimed are back in the shoebox. I'm keeping it. Someone might still stop me in the street with a face I half know."),
    Go("ep2"),
    Label("ep_s"),
    Her("The places I set for nobody, I picked up last and slowly. Thirty-some forks where nobody sat. It still looked like a meal."),
    Go("ep2"),
    Label("ep_g"),
    Her("The forks nobody claimed went to the dockers' canteen in a fruit crate. They'll be bent by Christmas. Good."),
    Label("ep2"),
    Choice(&[o("Eat something yourself", "ep_a"), o("Which fork was hers?", "ep_b")]),
    Label("ep_a"),
    Her("I am. Standing up, out of the pot, with the fork that has no mark. Like her."),
    Go("ep3"),
    Label("ep_b"),
    Her("The one with no mark. She didn't need one. Her plate was whichever one was left."),
    Label("ep3"),
    If(Has(E_LONG), "end_long"),
    If(Has(E_ONE), "end_one"),
    If(Has(E_STREET), "end_street"),
    Her("I washed forty forks in her sink and dried each one. Go to sleep. You made a decent list."),
    End(3),
    Label("end_long"),
    Her("They shut the roof door at three. I was last down, a pot in each hand. I didn't look back. My hands were full."),
    End(0),
    Label("end_one"),
    Her("We had it all carried down by three. Enough people came that there were plates to wash. I'm counting that."),
    End(1),
    Label("end_street"),
    Her("The roof went first. We watched from the curb with our plates. She'd have told everyone to finish eating, so I did."),
    End(2),
    // she is still in Calama
    Label("h_late"),
    Her("She wants to come. But her daughter has the truck until tomorrow noon, and the last bus down already left. I read the board three times."),
    Her("So I'm sleeping in Calama, on a couch, under a blanket with a llama on it. Nothing is cooked. Nobody knows the hour."),
    Choice(&[o("You'll make it", "hl1"), o("Call Mirta now", "hl2")]),
    Label("hl1"),
    Her("Sure. Say it again, slower."),
    Go("hl3"),
    Label("hl2"),
    Her("I called. She'll tell whoever she sees. She says the inspector was there all day and she didn't like his face."),
    Label("hl3"),
    Her("Señora Benita put the fork under her own pillow. I saw her do it."),
    Sys("Yasna is asleep in Calama"),
    Night,
    Sys("Friday"),
    Her("The bus left late. Now a truck is on its side outside Sierra Gorda and we've been stopped an hour. I can see our driver smoking."),
    Choice(&[o("Can you walk it?", "m0a"), o("Is Benita with you?", "m0b")]),
    Label("m0a"),
    Her("It's desert. There's a sign that says how far and I'm not going to tell you the number."),
    Go("m0m"),
    Label("m0b"),
    Her("Next to me. She wouldn't stay behind. She has the fork in her fist like a ticket."),
    Label("m0m"),
    Sys("Yasna is on the bus"),
    Wait(150),
    Her("Just got to the terminal. It's past one. Getting a taxi."),
    Sys("Yasna is in a taxi"),
    Wait(30),
    Her("There's a fence across the street door. Orange mesh. Ulloa is on the other side of it with his helmet on."),
    Her("He says some people came at one, stood around and left. He doesn't know who. He says he kept the men off the machine until two anyway."),
    Choice(&[o("Ask him for five minutes", "m1a"), o("Don't ask him", "m1b")]),
    Label("m1a"),
    Her("He let me stand inside the fence for five minutes. Not the roof. I looked up the stairwell and it was only a stairwell."),
    Go("m1m"),
    Label("m1b"),
    Her("I didn't ask. He has a schedule and a machine idling. He took his helmet off when Señora Benita walked past, though."),
    Label("m1m"),
    Her("The machine started at three. It's slower than you'd think. It eats from the top down, so the roof went first. I watched the tables go."),
    Choice(&[o("Where is Benita?", "m2a"), o("Come away from there", "m2b")]),
    Label("m2a"),
    Her("Next to me, holding my sleeve. She hasn't let go of the fork either."),
    Go("m2m"),
    Label("m2b"),
    Her("In a minute. I want to see it finish the roof."),
    Label("m2m"),
    Sys("Yasna is at the battery stall"),
    Wait(60),
    Her("Mirta sent a kid for bread and cheese. Señora Benita and I ate at her counter, with the forks. You can cut cheese with a fork if you're stubborn."),
    Her("So I have the box and no building. I'll take them around one at a time. One fork, one door. It will take months. I have months."),
    Her("Señora Benita says to start on her old street. She knows three more marks. She's been holding out on me."),
    End(4),
];

#[cfg(all(test, not(feature = "fast")))]
mod tests {
    use super::*;
    use crate::clock::{self, DAY};
    use crate::game::{ITEMS, PATH_MAX};
    use crate::story::{Vars, find};
    use std::collections::{BTreeMap, BTreeSet};

    /// Smallest and largest of a number over every path that reaches a point.
    #[derive(Clone, Copy, Debug, PartialEq)]
    struct Span(u32, u32);

    impl Span {
        fn add(self, n: u32) -> Span {
            Span(self.0 + n, self.1 + n)
        }
        fn join(self, o: Span) -> Span {
            Span(self.0.min(o.0), self.1.max(o.1))
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq)]
    struct Stat {
        lines: Span,
        choices: Span,
        /// Minutes she is away by day.
        away: Span,
        nights: Span,
        /// The clock of a reader who answers at once, and when that reader's story day began.
        clock: Span,
        day: Span,
        chars: Span,
        her: Span,
    }

    impl Stat {
        fn join(self, o: Stat) -> Stat {
            Stat {
                lines: self.lines.join(o.lines),
                choices: self.choices.join(o.choices),
                away: self.away.join(o.away),
                nights: self.nights.join(o.nights),
                clock: self.clock.join(o.clock),
                day: self.day.join(o.day),
                chars: self.chars.join(o.chars),
                her: self.her.join(o.her),
            }
        }
    }

    const START: u32 = 9000 * DAY + 9 * 60;

    /// Every state the script can be in at every node, with the spans of what led there. Jumps only go down, so
    /// one pass from the top sees them all.
    fn walk() -> (BTreeMap<u8, Stat>, BTreeSet<usize>) {
        let z = Span(0, 0);
        let first = Stat { lines: z, choices: z, away: z, nights: z, clock: Span(START, START), day: Span(START, START), chars: z, her: z };
        let mut at: BTreeMap<usize, BTreeMap<Vars, Stat>> = BTreeMap::new();
        at.entry(0).or_default().insert(Vars::default(), first);
        let (mut ends, mut seen) = (BTreeMap::<u8, Stat>::new(), BTreeSet::new());
        let target = |pc: usize, label: &str| find(SCRIPT, pc, label).unwrap_or_else(|| panic!("node {pc}: no label {label} below it"));
        while let Some((pc, states)) = at.pop_first() {
            seen.insert(pc);
            let node = *SCRIPT.get(pc).unwrap_or_else(|| panic!("a path runs off the end of the script"));
            for (vars, st) in states {
                let mut put = |to: usize, vars: Vars, st: Stat| {
                    assert!(to > pc);
                    at.entry(to).or_default().entry(vars).and_modify(|s| *s = s.join(st)).or_insert(st);
                };
                match node {
                    Label(_) => put(pc + 1, vars, st),
                    Do(fx) => {
                        let mut v = vars;
                        v.apply(fx);
                        put(pc + 1, v, st);
                    }
                    If(c, l) => put(if vars.test(c) { target(pc, l) } else { pc + 1 }, vars, st),
                    Go(l) => put(target(pc, l), vars, st),
                    Her(t) | Sys(t) => {
                        let her = u32::from(matches!(node, Her(_)));
                        let st = Stat { lines: st.lines.add(1), her: st.her.add(her), chars: st.chars.add(t.len() as u32), ..st };
                        put(pc + 1, vars, st);
                    }
                    Choice(opts) => {
                        for o in opts {
                            let mut v = vars;
                            o.fx.iter().for_each(|&fx| v.apply(fx));
                            let to = if o.go.is_empty() { pc + 1 } else { target(pc, o.go) };
                            put(to, v, Stat { choices: st.choices.add(1), ..st });
                        }
                    }
                    Wait(m) => {
                        assert!((10..=180).contains(&m), "node {pc}: a wait of {m} min");
                        assert!(matches!(SCRIPT[pc - 1], Sys(_)), "node {pc}: a wait says what she is doing");
                        let st = Stat { away: st.away.add(u32::from(m)), clock: st.clock.add(u32::from(m)), ..st };
                        put(pc + 1, vars, st);
                    }
                    Night => {
                        assert!(matches!(SCRIPT[pc - 1], Sys(t) if t.contains("asleep")));
                        let end = Span(clock::night_end(st.clock.0, st.day.0), clock::night_end(st.clock.1, st.day.1));
                        assert_eq!((end.0 % DAY, end.1 % DAY), (clock::MORNING, clock::MORNING));
                        put(pc + 1, vars, Stat { nights: st.nights.add(1), clock: end, day: end, ..st });
                    }
                    End(id) => {
                        ends.entry(id).and_modify(|s| *s = s.join(st)).or_insert(st);
                    }
                }
            }
        }
        (ends, seen)
    }

    #[test]
    fn every_node_is_reached_every_jump_lands_and_every_path_ends() {
        let (ends, seen) = walk();
        for pc in 0..SCRIPT.len() {
            // a label is reached by its jumps, which land on the node after it: those are checked below
            assert!(seen.contains(&pc) || matches!(SCRIPT[pc], Label(_)), "node {pc} is never reached: {:?}", SCRIPT[pc]);
        }
        assert_eq!(ends.keys().copied().collect::<Vec<_>>(), [0, 1, 2, 3, 4], "every ending is reached");
        // labels are unique, and each one is jumped to
        let labels: Vec<&str> = SCRIPT.iter().filter_map(|n| if let Label(l) = n { Some(*l) } else { None }).collect();
        let unique: BTreeSet<&str> = labels.iter().copied().collect();
        assert_eq!(labels.len(), unique.len());
        let mut used = BTreeSet::new();
        for n in SCRIPT {
            match *n {
                If(_, l) | Go(l) => {
                    used.insert(l);
                }
                Choice(opts) => used.extend(opts.iter().map(|o| o.go).filter(|g| !g.is_empty())),
                _ => {}
            }
        }
        assert_eq!(used, unique);
        assert!(matches!(SCRIPT.last(), Some(End(_))));
    }

    #[test]
    fn a_reading_is_four_to_five_days_and_fits_the_thread_and_the_save() {
        let (ends, _) = walk();
        let text: usize = SCRIPT
            .iter()
            .map(|n| match *n {
                Her(t) | Sys(t) => t.len(),
                Choice(opts) => opts.iter().map(|o| o.text.len()).sum(),
                _ => 0,
            })
            .sum();
        println!("script: {} nodes, {text} bytes of text", SCRIPT.len());
        assert!(text <= 30 * 1024);
        for (id, s) in &ends {
            let days = |t: u32| (t - START) as f32 / DAY as f32;
            println!(
                "{:<21} her lines {}..{}  all lines {}..{}  choices {}..{}  away by day {}..{} min  nights {}..{}  done {:.2}..{:.2} days after a 9:00 start",
                ENDINGS[usize::from(*id)], s.her.0, s.her.1, s.lines.0, s.lines.1, s.choices.0, s.choices.1, s.away.0, s.away.1, s.nights.0, s.nights.1, days(s.clock.0), days(s.clock.1)
            );
            assert_eq!((s.nights.0, s.nights.1), (4, 4));
            assert!(s.her.0 >= 70 && s.her.1 <= 115 && s.lines.1 <= 140, "{s:?}");
            assert!(s.choices.0 >= 25 && s.choices.1 <= 35, "{s:?}");
            assert!(days(s.clock.0) >= 3.9 && days(s.clock.1) <= 5.0);
            assert!(s.choices.1 as usize <= PATH_MAX);
            // every line, every answer and a "back since" line fit the thread
            assert!((s.lines.1 + s.choices.1) as usize + 1 <= ITEMS);
        }
    }
}
