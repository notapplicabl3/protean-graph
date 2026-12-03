"""TeX math in a seat's JSON reply: one repair before the decode keeps each TeX command whole.

A seat answers one JSON object, and the text that the console draws is a JSON string in it. A model that writes a TeX
command with one backslash loses it in the decode: `\\frac` gives a form feed and `rac`, `\\theta` a tab and `heta`,
`\\nabla` a line break and `abla`, `\\beta` a backspace, `\\rho` a carriage return, and `\\alpha` fails the decode.
`repair` runs on the raw text before `director.first_object`, in the chat seat's decode (`chat.answer_of`) and in the
thinker's (`director.decode_move`). It doubles only a backslash that starts a TeX command, so the decode keeps the
command. A correct reply holds no sure command (see `repair`), so it decodes as it did before.

Limits. A string with no sure command keeps today's reading: `\\theta` alone is still a tab, and `\\nabla` alone a line
break. In a string with a sure command, a real line break or tab before letters that make a TeX name reads as that
name: a line break before "e.g." gives `\\ne`, a tab before "an" gives `\\tan`. A backspace, a form feed or a carriage
return before letters that make a TeX name reads as that name in any string. A word that is no TeX name, such as
`\\new`, stays a JSON escape. `\\\\` before a word, a bracket or a brace is one backslash, as in a reply that doubles
each backslash. A JSON string is found by its quotes from the start of the text: a stray quote before the object stops
the repair of that object, and its decode is today's.

The stream of a chat reply (`chat.ReplyReader`) repairs the reply's string as it arrives (`Mend`), so each delta is a
piece of the repaired reply that the `done` answer and the transcript hold. Its limit: the stream reads the first
object from its first `{`, so text with a quote before the object can read otherwise than the decode.
"""

from __future__ import annotations

import re

# The letter names of KaTeX's support table (`docs/support_table.md` at tag v0.18.5): every name that the table does
# not mark "Not supported".
COMMANDS = frozenset("""
AA aa above acute AE ae alef alefsym aleph allowbreak Alpha alpha amalg And angl angle angln approx approxcolon
approxcoloncolon approxeq arccos arcctg arcsin arctan arctg arg argmax argmin arraystretch ast asymp atop backepsilon
backprime backsim backsimeq backslash bar barwedge Bbb Bbbk bcancel because begin begingroup Beta beta beth between bf
Big big bigcap bigcirc bigcup Bigg bigg Biggl biggl Biggm biggm Biggr biggr Bigl bigl Bigm bigm bigodot bigoplus
bigotimes Bigr bigr bigsqcup bigstar bigtriangledown bigtriangleup biguplus bigvee bigwedge binom blacklozenge
blacksquare blacktriangle blacktriangledown blacktriangleleft blacktriangleright bm bmod bold boldsymbol bot bowtie Box
boxdot boxed boxminus boxplus boxtimes Bra bra brace brack Braket braket breve bull bullet Bumpeq bumpeq cal cancel Cap
cap cdot cdotp cdots ce centerdot cfrac ch char check checkmark Chi chi choose circ circeq circlearrowleft
circlearrowright circledast circledcirc circleddash circledR circledS clubs clubsuit cnums colon Colonapprox
colonapprox coloncolon coloncolonapprox coloncolonequals coloncolonminus coloncolonsim Coloneq coloneq Coloneqq
coloneqq colonequals colonminus Colonsim colonsim color colorbox complement Complex cong coprod copyright cos cosec
cosh cot cotg coth cr csc ctg cth Cup cup curlyeqprec curlyeqsucc curlyvee curlywedge curvearrowleft curvearrowright
dag Dagger dagger daleth Darr dArr darr dashleftarrow dashrightarrow dashv dbinom dblcolon ddag ddagger ddddot dddot
ddot ddots def deg degree Delta delta det dfrac diagdown diagup Diamond diamond diamonds diamondsuit digamma dim
displaystyle div divideontimes dot Doteq doteq doteqdot dotplus dots dotsb dotsc dotsi dotsm dotso doublebarwedge
doublecap doublecup Downarrow downarrow downdownarrows downharpoonleft downharpoonright edef ell emph empty emptyset
end endgroup enspace Epsilon epsilon eqcirc Eqcolon eqcolon Eqqcolon eqqcolon eqsim eqslantgtr eqslantless equalscolon
equalscoloncolon equiv Eta eta eth exist exists exp expandafter fallingdotseq fbox fcolorbox Finv flat footnotesize
forall frac frak frown futurelet Game Gamma gamma gcd gdef ge genfrac geq geqq geqslant gets gg ggg gggtr gimel global
gnapprox gneq gneqq gnsim grave gt gtrapprox gtrdot gtreqless gtreqqless gtrless gtrsim gvertneqq H Harr hArr harr hat
hbar hbox hdashline hearts heartsuit hline hom hookleftarrow hookrightarrow hphantom href hskip hslash hspace htmlClass
htmlData htmlId htmlStyle Huge huge i iff iiint iint Im image imageof imath impliedby implies in includegraphics inf
infin infty injlim int intercal intop Iota iota isin it j jmath Join Kappa kappa KaTeX ker kern Ket ket Lambda lambda
land lang langle LARGE Large large Larr lArr larr LaTeX lBrace lbrace lbrack lceil ldotp ldots le leadsto left
Leftarrow leftarrow leftarrowtail leftharpoondown leftharpoonup leftleftarrows Leftrightarrow leftrightarrow
leftrightarrows leftrightharpoons leftrightsquigarrow leftthreetimes leq leqq leqslant lessapprox lessdot lesseqgtr
lesseqqgtr lessgtr lesssim let lfloor lg lgroup lhd lim liminf limits limsup ll llap llbracket llcorner Lleftarrow lll
llless lmoustache ln lnapprox lneq lneqq lnot lnsim log long Longleftarrow longleftarrow Longleftrightarrow
longleftrightarrow longmapsto Longrightarrow longrightarrow looparrowleft looparrowright lor lozenge lparen lq Lrarr
lrArr lrarr lrcorner Lsh lt ltimes lVert lvert lvertneqq maltese mapsto mathbb mathbf mathbin mathcal mathchoice
mathclap mathclose mathellipsis mathfrak mathinner mathit mathllap mathnormal mathop mathopen mathord mathpunct mathrel
mathring mathrlap mathrm mathscr mathsf mathsterling mathstrut mathtt max measuredangle medspace mho mid middle min
minuscolon minuscoloncolon minuso mkern mod models mp mskip Mu mu multimap N nabla natnums natural ncong ne nearrow neg
negmedspace negthickspace negthinspace neq newcommand newline nexists ngeq ngeqq ngeqslant ngtr ni nLeftarrow
nleftarrow nLeftrightarrow nleftrightarrow nleq nleqq nleqslant nless nmid nobreak nobreakspace noexpand nolimits
nonumber normalsize not notag notin notni nparallel nprec npreceq nRightarrow nrightarrow nshortmid nshortparallel nsim
nsubseteq nsubseteqq nsucc nsucceq nsupseteq nsupseteqq ntriangleleft ntrianglelefteq ntriangleright ntrianglerighteq
Nu nu nVDash nVdash nvDash nvdash nwarrow O o odot OE oe oiiint oiint oint Omega omega Omicron omicron ominus
operatorname operatornamewithlimits oplus origof oslash otimes over overbrace overbracket overgroup overleftarrow
overleftharpoon overleftrightarrow overline overlinesegment Overrightarrow overrightarrow overrightharpoon overset owns
P parallel partial perp phantom phase Phi phi Pi pi pitchfork plim plusmn pm pmb pmod pod pounds Pr prec precapprox
preccurlyeq preceq precnapprox precneqq precnsim precsim prime prod projlim propto providecommand Psi psi pu qquad quad
R r raisebox rang rangle Rarr rArr rarr ratio rBrace rbrace rbrack rceil Re real Reals reals relax renewcommand
restriction rfloor rgroup rhd Rho rho right Rightarrow rightarrow rightarrowtail rightharpoondown rightharpoonup
rightleftarrows rightleftharpoons rightrightarrows rightsquigarrow rightthreetimes risingdotseq rlap rm rmoustache
rparen rq rrbracket Rrightarrow Rsh rtimes rule rVert rvert S scriptscriptstyle scriptsize scriptstyle sdot searrow sec
sect Set set setminus sf sh sharp shortmid shortparallel Sigma sigma sim simcolon simcoloncolon simeq sin sinh
sixptsize small smallfrown smallint smallsetminus smallsmile smash smile sout space spades spadesuit sphericalangle
sqcap sqcup sqrt sqsubset sqsubseteq sqsupset sqsupseteq square ss stackrel star sub sube Subset subset subseteq
subseteqq subsetneq subsetneqq substack succ succapprox succcurlyeq succeq succnapprox succneqq succnsim succsim sum
sup supe Supset supset supseteq supseteqq supsetneq supsetneqq surd swarrow tag tan tanh Tau tau tbinom TeX text
textasciicircum textasciitilde textbackslash textbar textbardbl textbf textbraceleft textbraceright textcircled
textcolor textdagger textdaggerdbl textdegree textdollar textellipsis textemdash textendash textgreater textit textless
textmd textnormal textquotedblleft textquotedblright textquoteleft textquoteright textregistered textrm textsf
textsterling textstyle texttt textunderscore textup tfrac tg th therefore Theta theta thetasym thickapprox thicksim
thickspace thinspace tilde times tiny to top triangle triangledown triangleleft trianglelefteq triangleq triangleright
trianglerighteq tt twoheadleftarrow twoheadrightarrow u Uarr uArr uarr ulcorner underbar underbrace underbracket
undergroup underleftarrow underleftrightarrow underline underlinesegment underrightarrow underset unlhd unrhd Uparrow
uparrow Updownarrow updownarrow upharpoonleft upharpoonright uplus Upsilon upsilon upuparrows urcorner url utilde v
varDelta varepsilon varGamma varinjlim varkappa varLambda varliminf varlimsup varnothing varOmega varPhi varphi varPi
varpi varprojlim varpropto varPsi varrho varSigma varsigma varsubsetneq varsubsetneqq varsupsetneq varsupsetneqq
varTheta vartheta vartriangle vartriangleleft vartriangleright varUpsilon varXi vcentcolon vcenter Vdash vDash vdash
vdots vec vee veebar verb Vert vert vphantom Vvdash wedge weierp widecheck widehat widetilde wp wr xcancel xdef
xhookleftarrow xhookrightarrow Xi xi xLeftarrow xleftarrow xleftharpoondown xleftharpoonup xLeftrightarrow
xleftrightarrow xleftrightharpoons xlongequal xmapsto xRightarrow xrightarrow xrightharpoondown xrightharpoonup
xrightleftharpoons xtofrom xtwoheadleftarrow xtwoheadrightarrow yen Z Zeta zeta
""".split())  # noqa: SIM905 - the names stay one block of text; a list of them is one line of 10,000 characters
# The control symbols of the same table that JSON has no escape for. Not the text accents (`\'`, `\^`, `\~`, `\=`,
# `\.`, `\``): in a reply, those are slips more often than math.
SYMBOLS = frozenset("()[]{},;:!|#$%&_> ")
JSON_LETTERS = frozenset("bfnrtu")  # the letters that JSON reads as an escape after a backslash
MAYBE = frozenset("nt")  # a line break and a tab: a real reply uses them, so a name after them needs a sure command
_RUNS = re.compile(r"\\+")
_LETTERS = re.compile(r"[A-Za-z]+")
_HEX = re.compile(r"u[0-9a-fA-F]{4}")
_HEX_DIGITS = frozenset("0123456789abcdefABCDEF")


def repair(text: str) -> str:
    """`text` with each backslash that starts a TeX command doubled, inside each JSON string; `text` when none does.

    A TeX command is a backslash, then a letter run that is a name in `COMMANDS` (one letter only when JSON has no
    escape for it), or a backslash, then a character of `SYMBOLS`. A backslash that the one before it escapes never
    starts one, and `\\"`, `\\\\`, `\\/` and `\\uXXXX` are always JSON. A command is sure when JSON cannot read it
    (`\\alpha`, `\\(`, `\\underline`) or reads it as a backspace, a form feed or a carriage return (`\\beta`, `\\frac`,
    `\\rho`). A command after `\\n` or `\\t` (`\\nabla`, `\\theta`) is repaired only in a string that holds a sure one.
    In such a string, `\\\\` alone before white space or before a command is the TeX line break, and stays two
    backslashes."""
    if "\\" not in text:
        return text
    out, at = [], 0
    while (start := text.find('"', at)) >= 0:
        end = _string_end(text, start + 1)
        out += [text[at:start + 1], _string(text[start + 1:end]), text[end:end + 1]]
        at = end + 1
    out.append(text[at:])
    return "".join(out)


BACKSLASHES = re.compile(r"\\+")
DOUBLED_OPENERS = ("\\\\(", "\\\\[")  # `\\(` and `\\[` as a text holds them: a math opener with its backslash twice


def halved(text: str) -> str:
    """A decoded text whose every backslash was written twice, read once more. A seat that keeps a text of its JSON
    message can write each backslash of that text four times in its JSON answer, so the decoded text holds `\\\\(`
    where the text of before held `\\(`, and no formula can be set. The text is read once more only when each of its
    runs of backslashes has an even length and it holds a doubled math opener (`\\\\(` or `\\\\[`): then each run
    loses half of its backslashes. A text with one backslash that stands alone (a command, an opener) is not doubled,
    and it stays; so does a text with no doubled opener."""
    runs = BACKSLASHES.findall(text)
    if not runs or any(len(run) % 2 for run in runs) or not any(opener in text for opener in DOUBLED_OPENERS):
        return text
    return BACKSLASHES.sub(lambda found: found.group(0)[:len(found.group(0)) // 2], text)


def _string_end(text: str, at: int) -> int:
    """The index of the quote that ends the JSON string whose body starts at `at`; the text's length when none does."""
    while at < len(text):
        if text[at] == "\\":
            at += 2
        elif text[at] == '"':
            return at
        else:
            at += 1
    return len(text)


def _command(body: str, at: int) -> str | None:
    """`sure`, `maybe` or None: what the backslash just before `at` starts, a TeX command or a JSON escape."""
    char = body[at:at + 1]
    if char in SYMBOLS:
        return "sure"
    if _HEX.match(body, at):
        return None
    run = _LETTERS.match(body, at)
    if run is None or run.group() not in COMMANDS or (len(run.group()) == 1 and char in JSON_LETTERS):
        return None
    return "maybe" if char in MAYBE else "sure"


def _string(body: str) -> str:
    """One JSON string's body, repaired. Each run of backslashes is pairs, each a JSON `\\\\`, and at most one more,
    which escapes the character after the run."""
    runs = _runs(body)
    return _render(body, runs, _sure(runs))


Run = tuple[int, int, int, int, str | None, bool]  # start, end, pairs, odd, kind, broken


def _runs(body: str) -> list[Run]:
    """Each run of backslashes in one JSON string's body, with what it starts (`_command`) and whether it is the TeX
    line break that a sure string keeps (`broken`)."""
    runs = []
    for found in _RUNS.finditer(body):
        start, end = found.span()
        pairs, odd = divmod(end - start, 2)
        kind = _command(body, end) if odd else None
        after = body[end:end + 1]
        if odd:  # `\\` before a command, or before a JSON line break or tab
            broken = pairs == 1 and (kind is not None or after in ("n", "r", "t"))
        else:  # `\\` before white space
            broken = pairs == 1 and after.isspace()
        runs.append((start, end, pairs, odd, kind, broken))
    return runs


def _sure(runs: list[Run]) -> bool:
    return any(kind == "sure" for *_, kind, _ in runs)


def _render(body: str, runs: list[Run], sure: bool) -> str:
    """`body` with each of its runs written as the repair writes it, in a string that holds a sure command or not."""
    out, at = [], 0
    for start, end, pairs, odd, kind, broken in runs:
        out += [body[at:start], "\\" * (4 if sure and broken else 2 * pairs)]
        if odd:
            out.append("\\\\" if kind == "sure" or (kind == "maybe" and sure) else "\\")
        at = end
    out.append(body[at:])
    return "".join(out)


# --- the stream: one string's body as it arrives ---


class Mend:
    """The repair of one JSON string's body while its characters arrive, as `repair` makes it of the whole body.

    `push` takes the next characters and gives the repaired text that they settle. A run of backslashes is settled
    when the characters after it fix what it starts: the next character, and after an odd run the whole letter run
    and the four places of a `\\uXXXX` escape. So the text that waits is that run and the characters after it, and a
    cut of the text never splits a command, an escape or a run. One mark reads the whole body: whether it holds a sure
    command (`repair`). Until the first one arrives, each part is repaired as a string with none, so the text so far is
    today's reading; when it arrives after a part whose reading it changes (a `\\n` or a `\\t` before a TeX name, or
    `\\\\` before white space), `push` gives the repaired text of the whole body so far and true, once."""

    def __init__(self) -> None:
        self._body = ""  # the body's characters so far
        self._at = 0  # how many of them are repaired and given
        self._sure = False  # a sure command is in the part that is given
        self._leaned = False  # a part was given that reads otherwise in a string with a sure command

    def push(self, chars: str, closed: bool = False) -> tuple[str, bool]:
        """(the repaired text of what `chars` settle, false), with all of the body when `closed` (the string ended);
        or (the repaired text of the whole body so far, true) when the first sure command changes a part given."""
        self._body += chars
        cut = len(self._body) if closed else _settled_end(self._body, self._at)
        part = self._body[self._at:cut]
        runs = _runs(part)
        sure = self._sure or _sure(runs)
        again = sure and not self._sure and self._leaned
        if not sure and not self._leaned:
            self._leaned = _render(part, runs, True) != _render(part, runs, False)
        self._sure, self._at = sure, cut
        if again:
            return _string(self._body[:cut]), True
        return _render(part, runs, sure), False


def _settled_end(body: str, start: int) -> int:
    """Where the settled text of `body` ends, from `start` on: at the first run of backslashes that is not settled
    (`_settled`), else at the body's end."""
    for found in _RUNS.finditer(body, start):
        if not _settled(body, *found.span()):
            return found.start()
    return len(body)


def _settled(body: str, start: int, end: int) -> bool:
    """True when the characters after the run `body[start:end]` fix what the run is: a character that is no
    backslash follows it, and after an odd run that is a letter, the letter run has ended and a `\\uXXXX` escape can
    no longer come."""
    if end >= len(body):
        return False
    if (end - start) % 2 == 0 or not _LETTERS.match(body, end):
        return True
    if (body[end] == "u" and not _HEX.match(body, end) and len(body) < end + 5
            and all(char in _HEX_DIGITS for char in body[end + 1:])):
        return False
    return _HEX.match(body, end) is not None or _LETTERS.match(body, end).end() < len(body)
