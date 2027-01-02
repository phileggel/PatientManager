# The journeys

What the tester is asked, in the words of a person who wants something done. A journey never
names a button nor a screen.

## A first day

Played in French, with `app-fr`.

You have just installed the application, and it opens for the first time. Today you saw a new
patient, Claire Essai, for a consultation at 45 €, which her health fund is to pay. Record it.
Then record three other patients you saw today, one after the other: you want it to go fast.
You see that you typed a wrong amount for one of them: correct it. You also recorded one twice:
remove it. Then close the application, open it again, and see that everything is still there.

## A first day, in English

The journey above, its text unchanged, played with `app-en`.

## A workbook taken over

Played in French, with `app-fr`. Its file:
`src-tauri/tests/fixtures/excel/one_wrong_line.xlsx`.

Until now you kept your procedures in an Excel workbook, this one. Get what it holds into the
application. One of its lines has a mistake you made when typing it: find out which, and get
that procedure in all the same, dated 23 March 2026. Then check that the application holds the
three procedures of March, each with its patient, its date and its amount.

## A fund pays

Played in French, with `app-fr`. Its files:
`src-tauri/tests/fixtures/fund_pdf/happy_path_multi_fund.pdf`, then
`src-tauri/tests/fixtures/bank_pdf/wires_of_a_fund_statement.pdf`.

On 28 April 2025 you saw Alice Martin (number 1234567890123), 25 €, Bob Durand (number
9876543210987), 50 €, both paid by the fund `CPAM n° 931`, and Carol Bernard (number
5555555555555), 30 €, paid by the fund `MGEN`. Record these three procedures. The funds have now
sent their payment statement, the first file: get the application to say that they pay these
procedures. A few days later the bank's statement, the second file, shows the two transfers
received on your account, whose number is FR76 0000 0000 0000 0000 0000 000: get the
application to say that the money has arrived. Last, find out whether anything is still owed to you.
