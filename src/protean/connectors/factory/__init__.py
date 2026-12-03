"""The software factory as a connector: one folder with the four parts of a connector.

- The shell: `Factory.name` and `Factory.does` (`connector.py`), which every thinker message carries while the
  connector is on.
- The instructions: `instructions.md`, which the thinker reads with Read before its first order to the factory.
- The code: `connector.py` (the charter, the rows, the exchanges and the return), `door.py` (the client of the door).
- The default limits: `Factory.limits`, under `connectors.factory` in `brain/protean/config.json`.

Its dry scenarios are in `scenarios/`, and its scripted door is in `dry.py`.
"""

from protean.connectors.factory.connector import Factory

CONNECTOR = Factory()
