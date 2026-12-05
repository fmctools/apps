#!/usr/bin/env python3
"""Builds the English suggestion list for words.rs: sorted, front-coded, 8 popularity tiers.
Entry = one header byte (0x80 | tier<<4 | letters shared with the previous word) + the new ending (ASCII).
Run: python3 mkwords.py > en_words.txt   (the output is pasted into words.rs as `const EN`)"""
import sys
T0 = """the be to of and a in that have i it for not on with you do at this but by from they we say her she or an will my
one all would there what so up out if about who get go me when make can like time no just him know take people into your
good some could them see other than then now look only come its over think also back after use two how our work first well
way even new want because any these give day most us is are was were been has had am did does going got let yes ok okay hi
hello thanks thank please sorry where why while home here there's i'm i'll don't can't it's that's what's let's you're
where's how's we're they're i've he's she's didn't doesn't isn't wasn't won't""".split()
T1 = """tomorrow today tonight morning night evening afternoon yesterday soon later again always never maybe sure right wrong
fine great nice cool love miss need call text message send sent answer reply wait coming arrive arrived leave leaving left
late early busy free ready done sleep eat food lunch dinner breakfast hungry tired water phone battery charge car drive
driving bus train taxi road street house room door office work school class study exam test meeting meet met talk talking
told tell ask asked said thing things everything something nothing anything someone everyone anyone friend friends family
mother father brother sister mom dad man woman boy girl baby kid kids husband wife son daughter happy sad angry worried
hope wish believe understand remember forget forgot feel feeling felt hear heard seen saw show look looking find found
help helped hello goodbye bye welcome congratulations birthday wedding week weekend month year years hour hours minute
minutes second monday tuesday wednesday thursday friday saturday sunday january""".split()
T2 = """about above across actually almost along already although amazing another anyway around away bad bag beautiful because
before behind believe below best better between big bit black blue book bring brought buy bought came change check
children city clean close clothes coffee color come comes could country course cut dear different difficult doing door
down during each easy else enough every example excuse expensive face fast fell few find first five flight four free from
front full game gave gift girl glad gone hand happen happened hard hate having head hello high hold hot however hundred
idea important inside instead interesting its job keep kind knew large last learn least less life light little long lost
lot made many market may mean might mind money month much must myself near next nobody number often old once open
order own pain paper part pay people perfect picture place plan play point pretty probably problem question quick quiet
quite rain read real really reason rest ride room run safe same school search seem set several share shop short should
since small snow some soon sound start stay still stop store story strong such sun super sure take team tell ten thank
than their theirs them themselves though thought three through together told took top town travel tried true try turn
under until upon used usually very visit walk want warm watch way wear weather where whether white whole whose will
window wonderful word world worry would write written yeah young youth""".split()
T3 = """accept account address afraid agree airport alone alright angry apartment appointment around attention available
awesome bathroom beach beautiful bedroom believe bill birthday blessed bored bottom brother camera careful cause chance
chat cheap choose clear coming complete confirm continue conversation cousin crazy customer dangerous deal decide
delivery doctor dollar drink drop dude election email enjoy entire excellent excited exactly explain fight finally finish
forgive forward funny future garden glass god grocery guess guys hospital hotel however hurry image important invite
issue join journey kitchen laptop laugh lesson letter listen location luck manager married matter medicine message mistake
moment movie music neighbor news noise normal notice online parents party passport patient perhaps person pharmacy photo
pick pizza pleasure police popular position possible prayer prepare present price promise proud public quickly rather
receive recently remind repeat reply request result return review rich ring salary save secret serious service shirt
shopping simple single sister situation smile someone sometimes song sorry special sport station stuff success sudden
suggest suppose surprise sweet system tablet taste teacher telephone thanks ticket tired total touch trip trouble trust
truth unless upset useful vacation video voice wallet warning wash website welcome whatever whenever wherever whoever
wish without wonder worry yourself""".split()
import os
N=int(os.environ.get('N','330'))   # how many words to keep (the lists above are in order of importance)
order=[]
for ws in (T0,T1,T2,T3):
    for w in ws:
        if all(c.isalpha() and c.islower() and c.isascii() or c=="'" for c in w) and len(w)<=23 and w not in order:
            order.append(w)
order=order[:N]
BANDS=(5,12,24,42,75,130,220)   # rank -> tier 0..7, the most common words in the lowest tiers
seen={w:sum(i>=c for c in BANDS) for i,w in enumerate(order)}
words=sorted(seen)
out=bytearray(); prev=''
for w in words:
    p=0
    while p<min(len(prev),len(w),15) and prev[p]==w[p]: p+=1
    out.append(0x80|seen[w]<<4|p); out+=w[p:].encode(); prev=w
def lit(b):
    s=''
    for c in b:
        s+= '\\x%02x'%c if c>=0x80 or c in (34,92) else chr(c)
    return 'const EN: &[u8] = b"%s";'%s
print(lit(out))
sys.stderr.write('%d words, %d bytes \n'%(len(words),len(out)))
