# Model settings in Desktop

For how models enter the catalogue, see [model registry and usage](../providers.md#model-registry-and-usage).

The [model chooser](../../../apps/desktop/src/models/choice.rs) reads the CLI's offline
catalogue. A chat's model and reasoning choice are checked for the send
confirmation. An agent reply keeps message boundaries across retries.
The result distinguishes a declined request from a failed turn and
displays usage and estimated cost only when the engine supplies them.
