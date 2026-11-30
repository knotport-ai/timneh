# Reading and writing context

A node is the destination for context. A profile groups context for access and organization. A caller's identity and permissions on the node determine which profiles it can read and where it can write.

| Operation | Source of data | Destination | Authority |
| --- | --- | --- | --- |
| Write an entry from an application | Text and structured fields supplied by the app | Profiles selected by the caller | Signed-in caller with write access |
| Collect from a source | Input read by an enrolled adapter on a device | Profile selected when enrolling that source | Owner approves enrollment and the collector uploads the records |
| Read an entry | A stored entry visible to the caller | Application, CLI or Workbench | Caller with read access |
| Disconnect a source | An existing source enrollment | Future collection from that source stops | Owner of the enrollment |

An entry written by a script and a record emitted by an adapter are different objects. Read entries with the SDK's entry operations. Look for journal input among the records collected from that source. Choosing a profile for a journal does not give the journal program permission to browse other entries in the profile.

The [source adapter contract](adapters.md) describes what happens on the collector device. The [SDK guide](../packages/sdk-js/README.md) describes the caller and local runtime used for application operations.
