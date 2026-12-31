// Replays the scenarios of generate.mjs with the official C++ runtime, as a second reference.
//
//   clang++ -std=c++17 -O2 -ffp-contract=off -I <spine-cpp>/include cross_check.cpp <spine-cpp>/src/spine/*.cpp -o cross_check
//   ./cross_check <reference dir> <spine-runtimes/examples dir>
//
// spine-cpp computes in f32 like the candidates, while the TypeScript runtime computes in f64. Only bones, draw
// order, sequence frames and slot colors are written.
#include <spine/spine.h>

#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <fstream>
#include <iostream>
#include <iterator>
#include <map>
#include <memory>
#include <set>
#include <sstream>
#include <string>
#include <vector>

using namespace spine;

namespace spine {
	SpineExtension *getDefaultExtension() { return new DefaultSpineExtension(); }
}

static std::ofstream frames;

static void u(uint32_t v) { frames.write((const char *) &v, 4); }
static void f(float v) { frames.write((const char *) &v, 4); }

static std::string slurp(const std::string &path) {
	std::ifstream in(path, std::ios::binary);
	if (!in) {
		std::cerr << "cannot read " << path << "\n";
		std::exit(1);
	}
	return {std::istreambuf_iterator<char>(in), {}};
}

static std::vector<std::string> split(const std::string &line) {
	std::vector<std::string> fields;
	std::stringstream in(line);
	for (std::string field; std::getline(in, field, '\t');) fields.push_back(field);
	return fields;
}

struct Op {
	int step;
	std::string kind;
	int track;
	bool loop;
	float delay, mix, alpha;
	bool additive;
	float eventThreshold;
	std::string name;
};

static void writeFrame(int step, Skeleton &skeleton) {
	u(step);
	auto &bones = skeleton.getBones();
	u(bones.size());
	for (size_t i = 0; i < bones.size(); i++) {
		BonePose &p = bones[i]->getAppliedPose();
		u(bones[i]->isActive());
		for (float v : {p.getA(), p.getB(), p.getC(), p.getD(), p.getWorldX(), p.getWorldY()}) f(v);
	}
	auto &slots = skeleton.getSlots();
	auto &order = skeleton.getDrawOrder().getAppliedPose();
	u(slots.size());
	for (size_t i = 0; i < order.size(); i++) u(order[i]->getData().getIndex());
	for (size_t i = 0; i < slots.size(); i++) {
		SlotPose &p = slots[i]->getAppliedPose();
		Color &c = p.getColor(), &d = p.getDarkColor();
		u(UINT32_MAX);// attachment name
		u((uint32_t) p.getSequenceIndex());
		for (float v : {c.r, c.g, c.b, c.a}) f(v);
		u(p.hasDarkColor());
		for (float v : {d.r, d.g, d.b}) f(v);
	}
	u(0);                              // parts
	for (int i = 0; i < 4; i++) f(NAN);// bounds
	u(0);                              // bounding boxes
}

int main(int argc, char **argv) {
	if (argc != 3) {
		std::cerr << "usage: cross_check <reference dir> <examples dir>\n";
		return 2;
	}
	const std::string root = argv[1], examples = argv[2];
	auto resolve = [&](const std::string &path) { return (path.rfind("synthetic/", 0) == 0 ? root : examples) + "/" + path; };
	frames.open(root + "/cpp-frames.bin", std::ios::binary);
	std::ofstream offsets(root + "/cpp-offsets.txt");
	std::ifstream plan(root + "/plan.txt");
	std::map<std::string, SkeletonData *> rigs;

	std::string rig;
	std::vector<std::string> skins;
	std::vector<float> gravity, wind;
	std::vector<Op> ops;
	std::set<int> samples;
	float dt = 0, defaultMix = 0, moveX = 0, moveY = 0;
	size_t count = 0;
	for (std::string line; std::getline(plan, line);) {
		auto v = split(line);
		if (v[0] == "scenario") {
			rig = v[1];
			Bone::setYDown(v[3] == "1");
			defaultMix = std::stof(v[4]);
			moveX = std::stof(v[5]);
			moveY = std::stof(v[6]);
			dt = std::stof(v[7]);
			skins.clear(), gravity.clear(), wind.clear(), ops.clear(), samples.clear();
			if (!rigs.count(rig)) {
				const std::string text = slurp(resolve(v[2])), bytes = slurp(resolve(rig));
				auto *atlas = new Atlas(text.c_str(), (int) text.size(), "", nullptr, false);
				SkeletonData *data;
				String error;
				if (rig.substr(rig.size() - 5) == ".skel") {
					SkeletonBinary loader(*atlas);
					data = loader.readSkeletonData((const unsigned char *) bytes.data(), (int) bytes.size());
					error = loader.getError();
				} else {
					SkeletonJson loader(*atlas);
					data = loader.readSkeletonData(bytes.c_str());
					error = loader.getError();
				}
				if (!data) {
					std::cerr << rig << ": " << error.buffer() << "\n";
					return 1;
				}
				rigs[rig] = data;
			}
		} else if (v[0] == "gravity") {
			gravity = {std::stof(v[1]), std::stof(v[2])};
		} else if (v[0] == "wind") {
			wind = {std::stof(v[1]), std::stof(v[2])};
		} else if (v[0] == "skin") {
			skins.push_back(v[1]);
		} else if (v[0] == "op") {
			ops.push_back({std::stoi(v[1]), v[2], std::stoi(v[3]), v[4] == "1", std::stof(v[5]), std::stof(v[6]), std::stof(v[7]),
						   v[8] == "1", std::stof(v[9]), v.size() > 10 ? v[10] : ""});
		} else if (v[0] == "sample") {
			samples.insert(std::stoi(v[1]));
		} else if (v[0] == "run") {
			SkeletonData &data = *rigs[rig];
			Skeleton skeleton(data);
			Skin combined("combined");
			if (skins.size() == 1) skeleton.setSkin(skins[0].c_str());
			else if (skins.size() > 1) {
				for (auto &name : skins) combined.addSkin(*data.findSkin(name.c_str()));
				skeleton.setSkin(&combined);
			}
			skeleton.setupPoseSlots();
			if (!gravity.empty()) skeleton.setGravityX(gravity[0]), skeleton.setGravityY(gravity[1]);
			if (!wind.empty()) skeleton.setWindX(wind[0]), skeleton.setWindY(wind[1]);
			AnimationStateData mixes(data);
			mixes.setDefaultMix(defaultMix);
			AnimationState state(mixes);
			offsets << frames.tellp() << "\n";
			for (int step = 0; step <= *samples.rbegin(); step++) {
				for (auto &op : ops) {
					if (op.step != step) continue;
					TrackEntry &entry = op.kind == "set" ? state.setAnimation(op.track, op.name.c_str(), op.loop)
						: op.kind == "add"				 ? state.addAnimation(op.track, op.name.c_str(), op.loop, op.delay)
														 : state.setEmptyAnimation(op.track, op.mix);
					entry.setAlpha(op.alpha);
					entry.setAdditive(op.additive);
					entry.setEventThreshold(op.eventThreshold);
				}
				const float delta = step == 0 ? 0 : dt;
				state.update(delta);
				skeleton.update(delta);
				state.apply(skeleton);
				skeleton.setPosition(skeleton.getX() + moveX, skeleton.getY() + moveY);
				skeleton.updateWorldTransform(Physics_Update);
				if (samples.count(step)) writeFrame(step, skeleton);
			}
			count++;
		}
	}
	std::cout << "spine-cpp: " << count << " scenarios\n";
	// Loaded data lives until exit.
	return 0;
}
