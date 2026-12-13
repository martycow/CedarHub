// Made by CedarHub. It reads the dialogues next to it (Assets/CedarHub/Dialogues/*.json) and
// walks through them. Nothing in it draws: show Line and Choices in a UI of your own.
// An export replaces this file: keep code of your own elsewhere.
//
//   var talk = new CedarHub.Dialogues.DialogueRunner(json.text, variables);
//   while (!talk.Over) { Show(talk.Line); ... talk.Next(); or talk.Choose(index); }
using System;
using System.Collections.Generic;
using System.Linq;
using UnityEngine;

namespace CedarHub.Dialogues
{
    [Serializable] public sealed class Dialogue { public string name; public string[] start; public DialogueNode[] nodes; }

    [Serializable]
    public sealed class DialogueNode
    {
        public string id;
        // "line" or "choice".
        public string kind;
        public string speaker;
        // The text as it was written, and its key in the localization table.
        public string text;
        public string key;
        // The node may come when one of these groups holds; no groups mean always.
        public DialogueGroup[] needs;
        public DialogueChange[] does;
        public string[] next;
    }

    [Serializable] public sealed class DialogueGroup { public DialogueTest[] all; }
    [Serializable] public sealed class DialogueTest { public string name; public string op; public double value; }
    [Serializable] public sealed class DialogueChange { public string name; public string op; public double value; }

    /// Walks through one dialogue. Variables are numbers: a flag is 1 or 0, and one never set is 0.
    public sealed class DialogueRunner
    {
        readonly Dictionary<string, DialogueNode> nodes;
        readonly IDictionary<string, double> variables;

        /// The line being said; null while the player chooses, and at the end.
        public DialogueNode Line { get; private set; }
        /// What the player can answer now.
        public IReadOnlyList<DialogueNode> Choices { get; private set; } = Array.Empty<DialogueNode>();
        public bool Over => Line == null && Choices.Count == 0;

        public DialogueRunner(string json, IDictionary<string, double> variables)
        {
            var dialogue = JsonUtility.FromJson<Dialogue>(json);
            nodes = dialogue.nodes.ToDictionary(node => node.id);
            this.variables = variables;
            Enter(dialogue.start);
        }

        /// Goes on after the line.
        public void Next()
        {
            if (Line != null)
                Enter(Line.next);
        }

        public void Choose(int index)
        {
            var choice = Choices[index];
            Apply(choice);
            Enter(choice.next);
        }

        void Enter(string[] ids)
        {
            Line = null;
            Choices = Array.Empty<DialogueNode>();
            var open = ids.Select(id => nodes[id]).Where(Holds).ToList();
            if (open.Count == 0)
                return;
            // The first node that may come decides: a line is said, choices come together.
            if (open[0].kind == "choice")
            {
                Choices = open.Where(node => node.kind == "choice").ToList();
                return;
            }
            Line = open[0];
            Apply(Line);
        }

        double Value(string name) => variables.TryGetValue(name, out var value) ? value : 0;

        bool Holds(DialogueNode node) => node.needs == null || node.needs.Length == 0 || node.needs.Any(group => group.all.All(Holds));

        bool Holds(DialogueTest test)
        {
            var value = Value(test.name);
            switch (test.op)
            {
                case "==": return value == test.value;
                case "!=": return value != test.value;
                case ">=": return value >= test.value;
                case "<=": return value <= test.value;
                case ">": return value > test.value;
                case "<": return value < test.value;
                default: return false;
            }
        }

        void Apply(DialogueNode node)
        {
            if (node.does == null)
                return;
            foreach (var change in node.does)
                variables[change.name] = change.op == "+=" ? Value(change.name) + change.value : change.op == "-=" ? Value(change.name) - change.value : change.value;
        }
    }
}
