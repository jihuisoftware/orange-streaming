# Find questions asked by several accounts

Use **多人同问** in the independent studio, a Windows room or the team console to find repeated requests, for example when several viewers ask to see the orange cat. The view uses pending comments. No model, speech engine or extra platform request is involved.

## Use the list

1. Open **观众评论** or the team's YouTube queue. Choose the scope first. On the local desk you can filter by destination, nickname or text. In both desks you can use **只看候选** to count only shortlisted questions.
2. Enable **多人同问**. Each group needs at least two distinct accounts. The first number counts accounts and the second counts eligible messages. Groups with more accounts come first. Ties follow the first matching row in the current queue, including shortlist priority. Use the page controls for more than twelve groups.
3. Choose **查看原文**. Check the wording, source and author on the original rows. Adding a row to the [shortlist](comment-shortlists.md), skipping it or answering it affects that comment alone. Exit the group view and clear the filters to change the shared order.
4. Use **返回同问列表** to inspect another group. Clear **多人同问** to return to all matching comments. If the row that opened a group disappears or fewer than two accounts remain, review the updated list before acting again.

Displaying a group never puts a message on the programme. A [question card](live-cards.md) still requires preview and confirmation. An approved response follows the existing local or [team review](team-replies.md) process. The desk never sends a group reply to chat. Viewer mutes and provider moderation retain their normal scope. A removed comment cannot erase frames or audio already sent.

## What counts as the same question

- Full-width ASCII characters use their ordinary forms. Surrounding whitespace, repeated spaces and trailing question marks do not create separate groups. For example, `试播杯 Ａ２？` matches `试播杯 A2`.
- Letter case, word boundaries, prices, signs and internal punctuation remain significant. `A2` differs from `A 2` and `5.0` differs from `50`. A message needs at least one letter or number. This comparison does not infer meaning or translate text.
- Accounts count separately on each destination. Two viewers with the same nickname can both count. One account sending three matching messages to one chat contributes one account and up to three rows. The count describes accounts in the visible inbox. It cannot establish the number of unique people or the outcome of a poll.
- The desk groups all eligible rows before paging. Source limits, moderation, pace limits and ten-minute expiry still apply. Votes accepted by a live poll do not enter this queue.

## Local rehearsal

Start a recording with no publishing destinations. In [模拟评论排练](comment-rehearsal.md), choose **1 号** and click **模拟提问 · 小猫** twice. Switch to **2 号** and click the same example once. Enable **多人同问**. Expect two accounts and three original messages. Open the group, add one message to the shortlist and try editing its on-screen wording. No graphic should appear before you confirm. Withdrawing the simulated messages clears the group.

## Team deployment and privacy

A compatible service returns separate `audience.topics.pending` and `audience.topics.shortlisted` lists computed from the same pending snapshot. Each group contains only an account count and existing internal comment IDs. The server does not send account hashes or store a second copy of the questions. An older pending row without an account marker remains available in the regular inbox. Older services without the index retain the standard queue. No database migration or change to operator permissions is required. The team console refreshes counts with the show and still checks individual edits against the current generation.

## Reproduce

Run `cargo test --locked --workspace` for normalization, UI selection, moderation, filters, pagination and rehearsal checks. The [shortlist regression](comment-shortlists.md#local-regression) includes a temporary PostgreSQL service, an upgrade, a restart, concurrent edits, simulated provider events and tenant checks. For a matching development build set the two worker variables to `target/portable-0.2.183-questions/orange-media-worker.exe` and the server variable to `target/portable-0.2.183-questions/orange-team-server.exe`. The packaged card tests open the group, choose an original message and verify the approved graphic and its removal in two local RTMP outputs and a recording. Physical devices and real platform delivery need separate checks.
