# The tool library

version: 2

## Lending

- P-1 | promise | A member finds a tool by its name, by what it is used for and by its number.
- P-2 | promise | A tool that somebody has is shown with the day on which it comes back.
- P-3 | promise | A member borrows a tool for two weeks and sees the last day before they confirm.
  more: A loan lasts two weeks, and the day on which the tool is taken does not count.
- P-4 | promise | A loan can be made longer once, by one more week, while nobody waits for the tool.
  more: A loan lasts two weeks, and the day on which the tool is taken does not count.
- P-5 | promise | The list at the desk names every loan that has lasted longer than two weeks, the oldest first.
  more: A loan lasts two weeks, and the day on which the tool is taken does not count.
- P-6 | promise | A member has at most five tools at a time.
- P-7 | promise | When the last tool of a kind is taken, the next member can put their name on a list and gets it within two weeks.
  more: A loan lasts two weeks, and the day on which the tool is taken does not count.
- P-8 | promise | Two members cannot borrow one tool, also when both confirm in the same second.

## Reminders

- P-9 | promise | Three days before a tool is due, the member gets a mail with its name and the last day.
- P-10 | promise | On the day after the last day, the member gets a second mail, and the desk sees the name.
- P-11 | promise | A member who waits for a tool gets a mail within ten minutes after it came back.
- P-12 | promise | A mail leaves between 8 and 20 o'clock and never at night.
- P-13 | promise | When a mail cannot be delivered, the desk sees it on the same day and calls.

## Money

- P-14 | promise | A member pays no deposit, and only guests leave 20 euros for a power tool.
- P-15 | promise | The deposit is paid back at the desk when the tool comes back to a guest, in the way in which it was paid.
- P-16 | promise | A broken tool costs the member at most 20 euros, whatever its price was.
- P-17 | promise | The desk prints the sum of all deposits of guests that it holds, for each day.
- P-18 | promise | Nobody has to pay for a tool that broke in normal use.

## Desk

- P-19 | promise | The desk lends a tool in three steps: the number of the tool, the number of the member, confirm.
- P-20 | promise | The desk can take back a tool also when a neighbour brings it, and writes down who brought it.
- P-21 | promise | A tool that comes back broken leaves the search at once and stands on the repair list.
- P-22 | promise | The desk makes a loan longer at the counter and on the telephone, after the member said their number.
- P-23 | promise | When the network is gone, the desk goes on lending, and the loans are saved when it is back.
- P-24 | promise | Each person at the desk signs in with a code of their own, so that every loan names who made it.

## Members

- P-25 | promise | A new member gets a card with a number within one visit.
- P-26 | promise | A member sees their own loans and no one else's.
- P-27 | promise | A member can leave, and after two weeks nothing but the number of their loans is kept.
- P-28 | promise | The page can be read and used with the keyboard alone.
- P-29 | promise | The page is there in English and in Spanish.
- P-30 | promise | A member under 16 borrows a power tool only with a parent at the desk.
- P-31 | promise | The search answers within one second with 4,000 tools.
- P-32 | promise | A picture of each tool stands beside its name.

## Slips

- P-34 | promise | The member gets the slip of a loan by mail within ten minutes.
