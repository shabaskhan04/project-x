# Glossary

| Word | Simple meaning |
| --- | --- |
| Gateway | The small program on your device that receives requests and sends replies. |
| Brain | The part that applies rules, searches memory and decides the reply. |
| Turn | One user message and one assistant reply saved together. |
| Chunk | A small memory card made from something you said. |
| Fact | A short key and value about you, such as `city: Pune`. |
| Vault | The secret box. Values stay local and are never sent to models or cloud. |
| Canary | A fake secret used in tests to prove secrets do not leak. |
| Cloud provider | An outside service that answers hard questions when you allow it. |
| Queue | A waiting line for questions that need cloud later. |
| TTL | Time to live. How long a queued job stays valid. |
| Dedupe | Reusing one job when the same question is asked again. |
| Context | Recent safe user turns sent to cloud only when you opt in. |
| Embedding | A list of numbers that helps search by meaning. |
| Index | A saved set of embeddings for fast search. |
| MCP | A standard way for X to call approved tools. |
| Worker | A separate computer that can take coding tasks. |
| Node | Another device in the cluster. The second A10 node is required in the full setup, but the cluster is not wired to chat yet. |
| Dashboard | The web page that shows and controls X through a safe tunnel. |
| Direct mode | The dashboard calls the phone gateway through an HTTPS tunnel. |
| Relay mode | The dashboard uses an encrypted mailbox when no tunnel is set. |
| Governor | A guard that stops heavy work when memory, heat or battery is not safe. |
| Heavy permit | A lock that allows only one heavy process at a time. |
| STT | Speech to text. Turning your voice into words. |
| TTS | Text to speech. Turning a reply into sound. |
| Happy path | The normal path where everything works. |
| Host test | A test on a computer, not on the real phone. |
| Device check | A test that must run on the real phone. |
| Required | A service or part that is mandatory in the full setup. |
| Optional | A part that is not needed or can be set up later. A local chat model is optional and not needed. The Linux coding worker is optional. |
